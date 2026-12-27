// What qcc adds to `dsh`, mounted by a patch overlay of the launch (`--patch`).
//
// Permission modes: `DSH_PERMISSION_MODE` alone does not hold, since a saved
// `permission.defaultPreset` overrides it and a resumed session keeps the knobs its log
// recorded. So every agent gets the knobs of qcc's mode as it is created, resumed sessions and
// sub-agents included.
//
// Skills: the session's skills of qcc are offered to dsh's `skill` tool, so they are not listed
// in the prompt. One switched on mid-session is asked from qcc at the next user message; one
// switched off stays until the next session, as qcc promises.
//
// Accounts: the profile's default route needs an API key, and the models of a signed-in DeepSeek
// account are listed a moment after `dsh` starts.
import { execFile } from 'node:child_process'
import { realpathSync, rmSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { dirname } from 'node:path'
import { promisify } from 'node:util'

export const name = 'qcc'
export const inject = ['tools', 'approval', 'permissionPresets', 'sandboxPolicy', 'llm', 'skills']

const KNOBS = {
  'read-only': { sandbox: 'read-only', approval: 'never' },
  ask: { sandbox: 'workspace-write', approval: 'ask' },
  'accept-edits': { sandbox: 'workspace-write', approval: 'ask' },
  full: { sandbox: 'danger-full-access', approval: 'never' },
}

// Tools that change nothing outside the session. A sub-agent's own calls pass the same checks.
const SESSION_ONLY = [
  'read', 'read_image', 'glob', 'grep', 'skill', 'todo_write',
  'get_goal', 'create_goal', 'update_goal',
  'job_list', 'job_output', 'job_kill',
  'list_agents', 'send_message', 'wait_agent', 'subagent', 'subagent_fork',
]

// What runs without a question in each mode; `null`: everything does.
const FREE = {
  // `bash` is checked by its command as well: the sandbox leaves the network and sockets open.
  'read-only': new Set([...SESSION_ONLY, 'bash']),
  ask: new Set([...SESSION_ONLY, 'web_search']),
  // Commands and edits are held by the workspace sandbox; leaving it asks.
  'accept-edits': new Set([...SESSION_ONLY, 'web_search', 'web_fetch', 'bash', 'workflow', 'write', 'edit', 'apply_patch']),
  full: null,
}

// Tools whose own sandbox asks before it lets a call out.
const ESCALATES = new Set(['bash', 'write', 'edit', 'apply_patch'])

// The rank dsh gives `customSkillDirs`: a project's own skill of the same name wins.
const SKILL_RANK = 300
const SKILL_NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/
const FRONTMATTER = /^---\r?\n[\s\S]*?\r?\n---\r?\n\s*/

const ACCOUNT = 'deepseek-account'
const KEY_ROUTE = 'deepseek-official'
const ACCOUNT_WAIT_MS = 8000

/**
 * Whether `command` is one of the looking commands and nothing else: no second command, no
 * redirection and no substitution.
 */
function looks(command, looking) {
  if (typeof command !== 'string') return false
  const line = command.trim()
  if (!looking.some(start => line === start || line.startsWith(`${start} `))) return false
  let quote = ''
  for (let at = 0; at < line.length; at++) {
    const char = line[at]
    if (quote === '\'') {
      if (char === '\'') quote = ''
    } else if (char === '`' || char === '$') {
      return false
    } else if (quote === '"') {
      if (char === '\\') at++
      else if (char === '"') quote = ''
    } else if (char === '\'' || char === '"') {
      quote = char
    } else if (';&|<>(){}\\\n\r'.includes(char)) {
      return false
    }
  }
  return quote === ''
}

function holdPermissions(ctx, mode, { looking, roots }) {
  const knobs = KNOBS[mode]
  const free = FREE[mode]
  const applied = new WeakSet()

  ctx.on('agent/created', ({ agent }) => {
    const { session } = agent
    const child = session.header.origin === 'subagent'
    // `default`: a session qcc once restricted goes back to what the user's settings say.
    const wanted = knobs ?? ctx.permissionPresets.resolve(ctx.permissionPresets.defaultPreset)
    session.append('sandbox/mode', { mode: wanted.sandbox })
    // A sub-agent asks nobody: what would need approval is refused.
    session.append('approval/policy', { policy: child ? 'never' : wanted.approval })
    if (wanted.sandbox === 'workspace-write') {
      for (const root of roots) {
        try {
          ctx.sandboxPolicy.registerWritableRoot(session, realpathSync(root))
        } catch (error) {
          console.error(`qcc: cannot make ${root} writable: ${error.message}`)
        }
      }
    }
    applied.add(agent)
  })

  if (mode === 'read-only') {
    ctx.tools.guard(execution => {
      if (!free.has(execution.name)) return `The session is read-only: ${execution.name} is not available.`
      if (execution.name === 'bash' && !looks(execution.arguments?.command, looking)) {
        return `The session is read-only: only these commands run, one at a time: ${looking.join(', ')}.`
      }
      return undefined
    })
  } else if (free) {
    ctx.on('tools/pre-execute', async (execution, next) => {
      const decision = await next()
      if (decision.kind !== 'allow' || free.has(execution.name)) return decision
      // Leaving the sandbox asks by itself; one question for one call.
      if (ESCALATES.has(execution.name) && execution.arguments?.sandbox_permissions === 'danger-full-access') {
        return decision
      }
      return { kind: 'ask', reason: `${execution.name} needs the user's approval` }
    })
  }

  // An agent the mode was never applied to (an event of a newer `dsh`) gets no tools.
  if (knobs !== undefined && mode !== 'full') {
    ctx.tools.guard(execution => execution.agent === undefined || applied.has(execution.agent)
      ? undefined
      : 'qcc could not apply the permission mode to this agent, so its tools are off.')
  }
}

/** What `qcc` answers, as JSON. */
async function qcc(...args) {
  const program = process.env.QCC_BIN || 'qcc'
  const { stdout } = await promisify(execFile)(program, [...args, '--json'], { timeout: 5000 })
  return JSON.parse(stdout)
}

/** The skills switched on in this thread that `known` lacks. */
async function switchedOn(thread, known) {
  const { skills } = await qcc('thread', 'skills', thread)
  const names = new Set(skills.filter(skill => skill.on && !known.has(skill.name)).map(skill => skill.name))
  if (names.size === 0) return []
  const all = await qcc('skill', 'list')
  return all.filter(skill => names.has(skill.name) && SKILL_NAME.test(skill.name) && skill.description)
}

function offerSkills(ctx, atStart) {
  const skills = new Map(atStart.map(skill => [skill.name, skill]))
  const candidate = ({ name, description, path }) => ({
    name,
    description,
    path,
    invocation: { modelInvocable: true, userInvocable: true },
    source: 'qcc',
    provider: 'qcc',
    rank: SKILL_RANK,
    resourceBase: { kind: 'directory', path: dirname(path) },
    locator: path,
  })

  let changed
  ctx.skills.registerProvider(control => {
    changed = control.invalidate
    return {
      name: 'qcc',
      list: async () => [...skills.values()].map(candidate),
      get: async chosen => ({
        ...chosen,
        content: (await readFile(chosen.locator, 'utf8')).replace(FRONTMATTER, ''),
      }),
    }
  })

  const thread = process.env.QCC_THREAD_ID
  if (!thread) return
  // Before `next`: the catalog of this step is taken after it.
  ctx.on('agent/pre-step', async ({ messages }, next) => {
    if (messages.some(message => message.source.kind === 'user')) {
      try {
        const added = await switchedOn(thread, skills)
        for (const skill of added) skills.set(skill.name, skill)
        if (added.length > 0) changed()
      } catch (error) {
        console.error(`qcc: cannot ask for the thread's skills: ${error.message}`)
      }
    }
    return next()
  })
}

const pause = ms => new Promise(resolve => setTimeout(resolve, ms))

/** The first model of the signed-in DeepSeek account; `undefined` without a sign-in. */
async function accountModel(ctx) {
  const deadline = Date.now() + ACCOUNT_WAIT_MS
  while (Date.now() < deadline) {
    try {
      const account = ctx.get('deepseekAccount')
      if (account !== undefined) {
        if ((await account.getState()).status === 'signed-out') return undefined
        const [first] = await ctx.llm.listModels(ACCOUNT)
        if (first !== undefined) return first.id
      }
    } catch {
      // The account's plugins are still mounting.
    }
    await pause(100)
  }
  return undefined
}

async function hasApiKey(ctx) {
  try {
    const [candidate] = ctx.get('deepseekAuth').candidates({
      consumer: 'qcc', accepts: ['api-key'], billing: 'api-key', destination: { path: '/v1/messages' },
    })
    return await candidate.configured()
  } catch {
    // Unknown: leave the profile's choice, whose error says what is missing.
    return true
  }
}

export async function apply(ctx) {
  const mode = process.env.QCC_DSH_MODE ?? ''
  const list = name => JSON.parse(process.env[name] || '[]')
  if (mode !== '') {
    if (mode !== 'default' && KNOBS[mode] === undefined) {
      throw new Error(`qcc: unknown permission mode ${JSON.stringify(mode)}`)
    }
    holdPermissions(ctx, mode, { looking: list('QCC_DSH_LOOKING'), roots: list('QCC_DSH_ROOTS') })
  }

  // Not set for a listing of models.
  if (process.env.QCC_DSH_SKILLS) offerSkills(ctx, list('QCC_DSH_SKILLS'))

  // A listing of models leaves no session behind: its history went here.
  const scratch = process.env.QCC_DSH_SCRATCH
  if (scratch) process.on('exit', () => rmSync(scratch, { recursive: true, force: true }))

  let fallback
  ctx.on('agent/created', ({ agent }) => {
    if (fallback === undefined || agent.session.header.origin === 'subagent') return
    if (agent.model.current()?.provider !== KEY_ROUTE) return
    agent.model.select({ provider: ACCOUNT, model: fallback })
  })
  const model = await accountModel(ctx)
  if (model !== undefined && !(await hasApiKey(ctx))) fallback = model

  // The ACP bridge waits for this: should this file stop loading, no session starts.
  ctx.provide('qccPermissions', true)
}
