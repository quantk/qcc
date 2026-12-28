import { Fragment, type ReactNode, createContext, memo, useContext, useMemo } from "react";
import ReactMarkdown, { type Components, type UrlTransform, defaultUrlTransform } from "react-markdown";
import remarkGfm from "remark-gfm";

import { fenceLanguage } from "../../state/codeBlocks";
import { markdownChunks } from "../../state/markdownChunks";
import { softBreakParts } from "../../state/softBreaks";
import { THREAD_REF_FROM_CODE_PROPERTY, THREAD_REF_PROPERTY, rehypeThreadRefs } from "../../state/threadRefs";

import { isFenceClosed } from "../../state/chart";
import { htmlBlockOpensAsPreview, isHtmlBlock, isInteractiveBlock } from "../../state/htmlPreview";
import { ChartBlock } from "./ChartBlock";
import { CodeFence } from "./CodeFence";
import { ExternalLink } from "./ExternalLink";
import { FileLink, useFileRef } from "./FileLinks";
import { HtmlBlock } from "./HtmlBlock";
import { MermaidDiagram } from "./MermaidDiagram";
import { MarkdownImage } from "./Pictures";
import { ThreadRef } from "./ThreadRef";

const InBlock = createContext(false);

/** Inside a link already: code there is not made a link of its own. */
const InLink = createContext(false);

/** Code keeps its columns: a thread's status mark would shift them. */
const InCode = createContext(false);

/** In a table, where long code and links are given places to wrap at their names' boundaries. */
const InTable = createContext(false);

/** The markdown around, of a reply still being written, where a block may be cut off; else null. */
const Streaming = createContext<string | null>(null);

/** Whether pages marked ```html interactive run: in an agent's own replies, not in files and notes. */
const Interactive = createContext(false);

type Fence = { source: string; start?: number; end?: number };

/** Whether the closing fence of a block has not arrived yet. */
function useFencePending({ start, end }: Fence): boolean {
  const streaming = useContext(Streaming);
  return streaming !== null && !isFenceClosed(streaming.slice(start, end));
}

function ChartFence(fence: Fence) {
  return <ChartBlock source={fence.source} pending={useFencePending(fence)} />;
}

function HtmlFence({ meta, ...fence }: Fence & { meta: unknown }) {
  const interactive = useContext(Interactive) && isInteractiveBlock(meta);
  const preview = htmlBlockOpensAsPreview(fence.source, meta);
  return <HtmlBlock source={fence.source} preview={preview} interactive={interactive} pending={useFencePending(fence)} />;
}

const FILE_LINK = "underline decoration-dotted underline-offset-2 hover:decoration-solid";

/** A path to a file opens the file viewer on a click; anything else stays inert. */
function LocalLink({ href, children }: { href: string; children: ReactNode }) {
  const target = useFileRef(href, false);
  if (target) {
    return (
      <FileLink target={target} className={FILE_LINK}>
        <InLink.Provider value={true}>{children}</InLink.Provider>
      </FileLink>
    );
  }
  return (
    <a href={href} title={href} onClick={(event) => event.preventDefault()}>
      <InLink.Provider value={true}>{children}</InLink.Provider>
    </a>
  );
}

/** Inline code that names a file of the thread (`src/a.rs:12`) links to it, once known to be there. */
function InlineCode({ className, text, children }: { className?: string; text: string | null; children: ReactNode }) {
  const linked = useContext(InLink);
  const target = useFileRef(linked ? "" : (text ?? ""), text !== null && !linked);
  const code = <code className={className}>{children}</code>;
  if (!target || text === null || linked) return code;
  return (
    <FileLink target={target} className={FILE_LINK}>
      {code}
    </FileLink>
  );
}

// Agent output is untrusted: links leave through a browser instead of navigating the app, and pictures are never fetched from the network.
const components: Components = {
  a: function Anchor({ href, children }) {
    const inTable = useContext(InTable);
    if (inTable && typeof children === "string") children = withSoftBreaks(children);
    const external = href !== undefined && /^https?:\/\//.test(href);
    if (href && !external && !/^[a-z][a-z0-9+.-]*:/i.test(href.replace(/^file:/, ""))) {
      return <LocalLink href={href}>{children}</LocalLink>;
    }
    const text = <InLink.Provider value={true}>{children}</InLink.Provider>;
    if (external) return <ExternalLink href={href}>{text}</ExternalLink>;
    return (
      <a href={href} title={href} onClick={(event) => event.preventDefault()}>
        {text}
      </a>
    );
  },
  span: function Span({ node, children, ...props }) {
    const inCode = useContext(InCode);
    const thread = node?.properties?.[THREAD_REF_PROPERTY];
    if (typeof thread !== "string") return <span {...props}>{children}</span>;
    if (node?.properties?.[THREAD_REF_FROM_CODE_PROPERTY]) {
      return <ThreadRef id={thread} variant="chip" unknown={<code>{thread}</code>} />;
    }
    return <ThreadRef id={thread} variant={inCode ? "code" : "chip"} />;
  },
  img: function Image({ alt, src }) {
    const linked = useContext(InLink);
    return <MarkdownImage src={typeof src === "string" ? src : ""} alt={alt ?? ""} inLink={linked} />;
  },
  // A ```mermaid block is drawn as its diagram, a ```chart one as its chart and an ```html
  // one as its page in a sandboxed frame; the `pre` around them goes away so the figure is
  // not shown as code.
  pre({ children, node }) {
    const code = node?.children[0];
    let language: string | null = null;
    if (code?.type === "element" && code.tagName === "code") {
      const className = code.properties?.className;
      if (isMermaid(className)) return <>{children}</>;
      const { start, end } = node!.position ?? {};
      const fence = { source: textOf(code).replace(/\n$/, ""), start: start?.offset, end: end?.offset };
      if (isChart(className)) return <ChartFence {...fence} />;
      if (isHtmlBlock(className)) return <HtmlFence {...fence} meta={code.data?.meta} />;
      language = fenceLanguage(className);
    }
    return (
      <CodeFence language={language} text={node ? textOf(node) : ""}>
        <InBlock.Provider value={true}>{children}</InBlock.Provider>
      </CodeFence>
    );
  },
  table({ children }) {
    return (
      <table>
        <InTable.Provider value={true}>{children}</InTable.Provider>
      </table>
    );
  },
  code: function Code({ className, children }) {
    const block = useContext(InBlock);
    const inTable = useContext(InTable);
    if (isMermaid(className)) return <MermaidDiagram source={String(children).replace(/\n$/, "")} />;
    const text = typeof children === "string" ? children : null;
    if (inTable && !block && text !== null) children = withSoftBreaks(text);
    children = <InCode.Provider value={true}>{children}</InCode.Provider>;
    if (block) return <code className={className}>{children}</code>;
    return (
      <InlineCode className={className} text={text}>
        {children}
      </InlineCode>
    );
  },
};

function withSoftBreaks(text: string): ReactNode {
  const parts = softBreakParts(text);
  if (parts.length === 1) return text;
  return parts.map((part, index) => (
    <Fragment key={index}>
      {index > 0 && <wbr />}
      {part}
    </Fragment>
  ));
}

/** The plugins may have cut the code's text into spans (thread ids). */
function textOf(node: { type: string; value?: unknown; children?: readonly unknown[] }): string {
  if (node.type === "text" && typeof node.value === "string") return node.value;
  return (node.children ?? []).map((child) => textOf(child as Parameters<typeof textOf>[0])).join("");
}

function isMermaid(className: unknown): boolean {
  const names = Array.isArray(className) ? className : String(className ?? "").split(" ");
  return names.includes("language-mermaid");
}

function isChart(className: unknown): boolean {
  const names = Array.isArray(className) ? className : String(className ?? "").split(" ");
  return names.includes("language-chart");
}

/** A picture's source is read, not followed: `imageSource` decides what it may be. */
const urlTransform: UrlTransform = (url, key, node) =>
  node.tagName === "img" && key === "src" ? url : defaultUrlTransform(url);

const plugins = [remarkGfm];
const rehypePlugins = [rehypeThreadRefs];

export const Markdown = memo(function Markdown(props: { text: string; streaming?: boolean; interactive?: boolean }) {
  const { text, streaming } = props;
  const chunks = useMemo(() => markdownChunks(text), [text]);
  return (
    <Interactive.Provider value={props.interactive === true}>
      <div className="markdown">
        {chunks.map((chunk, index) => (
          <Fragment key={index}>
            {index > 0 && "\n"}
            <Chunk text={chunk} streaming={streaming === true && index === chunks.length - 1} />
          </Fragment>
        ))}
      </div>
    </Interactive.Provider>
  );
});

/** Draws no element around its blocks, so that they stay side by side with those of the others. */
const Chunk = memo(function Chunk({ text, streaming }: { text: string; streaming: boolean }) {
  return (
    <Streaming.Provider value={streaming ? text : null}>
      <ReactMarkdown
        remarkPlugins={plugins}
        rehypePlugins={rehypePlugins}
        urlTransform={urlTransform}
        components={components}
      >
        {text}
      </ReactMarkdown>
    </Streaming.Provider>
  );
});
