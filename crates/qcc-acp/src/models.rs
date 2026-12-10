//! The protocol tells an agent's models only once a session exists, so an agent that can say them
//! on the command line is asked there, in one of three [`Format`]s: opencode 1.x's
//! `opencode models --verbose` prints one `provider/model` line per model, each followed by its
//! details as a JSON object spread over many lines; 2.x has no `--verbose` and answers
//! `opencode api --standalone GET /api/model` with one JSON document; and `agy models` prints
//! tab-separated `<id>\t<name>` lines, with effort-suffixed entries grouped into one model.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use qcc_plugin_sdk::stdio::{ProbeParser, exit_reason};
use qcc_plugin_sdk::types::{ModelInfo, Outcome};
use serde::Deserialize;
use serde::de::{IgnoredAny, MapAccess, Visitor};

/// What qcc takes from a model's details.
#[derive(Deserialize)]
struct Details {
    /// opencode's name for the model's effort levels.
    #[serde(default)]
    variants: Keys,
    #[serde(default)]
    limit: Limit,
    #[serde(default)]
    capabilities: Capabilities,
}

#[derive(Default, Deserialize)]
struct Limit {
    context: Option<u64>,
}

#[derive(Default, Deserialize)]
struct Capabilities {
    #[serde(default)]
    input: Inputs,
}

#[derive(Default, Deserialize)]
struct Inputs {
    image: Option<bool>,
}

/// An id/name suffix pair in a tab-separated model listing that identifies an effort level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffortSuffix {
    pub id: &'static str,
    pub name: &'static str,
    pub effort: &'static str,
}

/// How a model listing prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `provider/model` lines, each followed by the model's details as JSON or by nothing.
    Lines,
    /// One JSON object whose `data` has a [`ApiModel`] per model.
    Api,
    /// `<id>\t<name>` lines, grouping entries matching any of these [`EffortSuffix`]es into one
    /// model.
    TabSeparated(&'static [EffortSuffix]),
}

/// A command that lists the models, and how it prints them.
pub struct ModelsListing {
    pub args: &'static [&'static str],
    pub format: Format,
}

/// The major of a version as an agent prints it (`1.19.4`, `opencode v2.0.32`) or as ACP's
/// `agentInfo.version` has it.
pub fn major_version(text: &str) -> Option<u64> {
    let version = text.split_whitespace().last()?;
    version.trim_start_matches('v').split('.').next()?.parse().ok()
}

/// A parser for a listing in `format`.
pub fn probe(format: Format, agent: &'static str, table: ModelTable) -> Box<dyn ProbeParser> {
    match format {
        Format::Lines => Box::new(ModelsProbe::new(agent, table)),
        Format::Api => Box::new(ApiModelsProbe { agent, table, output: String::new() }),
        Format::TabSeparated(suffixes) => Box::new(TabModelsProbe::new(agent, suffixes)),
    }
}

/// What a session needs to know of its model and [`ModelInfo`] does not carry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelTraits {
    /// Tokens the model's context holds.
    pub context_window: Option<u64>,
    /// Whether the model looks at images; `None` when the agent did not say.
    pub images: Option<bool>,
}

/// The traits of every model the last listing named, by model id. Shared between the provider's
/// probe, which fills it, and its sessions, which read it whenever the model is known: a session
/// started before the listing finished still gets them.
pub type ModelTable = Rc<RefCell<HashMap<String, ModelTraits>>>;

/// An object's keys in the order the agent wrote them: effort levels go from the least to the
/// most thinking, and `serde_json`'s own map sorts them.
#[derive(Default)]
struct Keys(Vec<String>);

impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeysVisitor;
        impl<'de> Visitor<'de> for KeysVisitor {
            type Value = Keys;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Keys, A::Error> {
                let mut keys = Vec::new();
                while let Some((key, IgnoredAny)) = map.next_entry::<String, IgnoredAny>()? {
                    keys.push(key);
                }
                Ok(Keys(keys))
            }
        }
        deserializer.deserialize_map(KeysVisitor)
    }
}

pub struct ModelsProbe {
    agent: &'static str,
    models: Vec<ModelInfo>,
    traits: HashMap<String, ModelTraits>,
    table: ModelTable,
    /// The details of the last model, while they are still coming.
    details: Option<String>,
}

impl ModelsProbe {
    pub fn new(agent: &'static str, table: ModelTable) -> Self {
        Self { agent, models: Vec::new(), traits: HashMap::new(), table, details: None }
    }

    fn finish_details(&mut self) {
        let Some(text) = self.details.take() else { return };
        let Some(model) = self.models.last_mut() else { return };
        // Details it cannot read leave the model as the plain listing has it.
        if let Ok(details) = serde_json::from_str::<Details>(&text) {
            model.efforts = details.variants.0;
            let traits = ModelTraits {
                context_window: details.limit.context,
                images: details.capabilities.input.image,
            };
            if traits != ModelTraits::default() {
                self.traits.insert(model.id.clone(), traits);
            }
        }
    }
}

fn model(id: String, efforts: Vec<String>) -> ModelInfo {
    ModelInfo {
        name: id.clone(),
        id,
        description: None,
        is_default: false,
        efforts,
        // opencode does not say which level a model has unless told.
        default_effort: None,
    }
}

#[derive(Deserialize)]
struct ApiModels {
    data: Vec<ApiModel>,
}

/// A model as opencode 2.x's `/api/model` describes it.
#[derive(Deserialize)]
struct ApiModel {
    id: String,
    #[serde(rename = "providerID")]
    provider: String,
    /// Effort levels, from the least to the most thinking.
    #[serde(default)]
    variants: Vec<ApiVariant>,
    #[serde(default)]
    limit: Limit,
    #[serde(default)]
    capabilities: ApiCapabilities,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct ApiVariant {
    id: String,
}

#[derive(Default, Deserialize)]
struct ApiCapabilities {
    /// Kinds of input: `text`, `image`, `pdf`, …
    input: Option<Vec<String>>,
}

pub struct ApiModelsProbe {
    agent: &'static str,
    table: ModelTable,
    output: String,
}

impl ProbeParser for ApiModelsProbe {
    fn on_line(&mut self, line: &str) -> Option<Result<Outcome, String>> {
        self.output.push_str(line);
        self.output.push('\n');
        None
    }

    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Result<Outcome, String> {
        if code != Some(0) {
            return Err(exit_reason(self.agent, code, stderr));
        }
        let listing: ApiModels = serde_json::from_str(&self.output)
            .map_err(|error| format!("cannot read {}'s models: {error}", self.agent))?;
        let mut models = Vec::new();
        let mut traits = HashMap::new();
        for listed in listing.data.into_iter().filter(|model| model.enabled != Some(false)) {
            let id = format!("{}/{}", listed.provider, listed.id);
            let found = ModelTraits {
                context_window: listed.limit.context,
                images: listed
                    .capabilities
                    .input
                    .map(|input| input.iter().any(|kind| kind == "image")),
            };
            if found != ModelTraits::default() {
                traits.insert(id.clone(), found);
            }
            models.push(model(id, listed.variants.into_iter().map(|variant| variant.id).collect()));
        }
        *self.table.borrow_mut() = traits;
        Ok(Outcome::Models(models))
    }
}

fn effort_rank(effort: &str) -> usize {
    match effort {
        "none" => 0,
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        "xhigh" => 4,
        "max" => 5,
        _ => 6,
    }
}

fn split_effort<'a>(
    id: &'a str,
    name: &'a str,
    suffixes: &[EffortSuffix],
) -> (&'a str, &'a str, Option<&'static str>) {
    for suffix in suffixes {
        if let (Some(base_id), Some(base_name)) =
            (id.strip_suffix(suffix.id), name.strip_suffix(suffix.name))
            && !base_id.is_empty()
            && !base_name.is_empty()
        {
            return (base_id, base_name, Some(suffix.effort));
        }
    }
    (id, name, None)
}

/// Parser for `<id>\t<name>` model listings, collapsing effort-suffixed entries into a single
/// model with `efforts`.
pub struct TabModelsProbe {
    agent: &'static str,
    suffixes: &'static [EffortSuffix],
    models: Vec<ModelInfo>,
    index: HashMap<String, usize>,
}

impl TabModelsProbe {
    pub fn new(agent: &'static str, suffixes: &'static [EffortSuffix]) -> Self {
        Self { agent, suffixes, models: Vec::new(), index: HashMap::new() }
    }
}

impl ProbeParser for TabModelsProbe {
    fn on_line(&mut self, line: &str) -> Option<Result<Outcome, String>> {
        let (raw_id, raw_name) = line.trim_end().split_once('\t')?;
        let id = raw_id.trim();
        let name = raw_name.trim();
        if id.is_empty() || id.contains(char::is_whitespace) || name.is_empty() {
            return None;
        }
        let (base_id, base_name, effort) = split_effort(id, name, self.suffixes);
        let at = *self.index.entry(base_id.to_owned()).or_insert_with(|| {
            let idx = self.models.len();
            self.models.push(ModelInfo {
                id: base_id.to_owned(),
                name: base_name.to_owned(),
                description: None,
                is_default: false,
                efforts: Vec::new(),
                default_effort: None,
            });
            idx
        });
        if let Some(effort) = effort {
            let efforts = &mut self.models[at].efforts;
            if !efforts.iter().any(|known| known == effort) {
                efforts.push(effort.to_owned());
                efforts.sort_by_key(|e| effort_rank(e));
            }
        }
        None
    }

    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Result<Outcome, String> {
        if code == Some(0) {
            Ok(Outcome::Models(std::mem::take(&mut self.models)))
        } else {
            Err(exit_reason(self.agent, code, stderr))
        }
    }
}

impl ProbeParser for ModelsProbe {
    fn on_line(&mut self, line: &str) -> Option<Result<Outcome, String>> {
        if let Some(details) = &mut self.details {
            details.push_str(line);
            details.push('\n');
            // The object is printed indented: only its own closing brace is at the line start.
            if line.trim_end() == "}" {
                self.finish_details();
            }
            return None;
        }
        if line.trim_end() == "{" && !self.models.is_empty() {
            self.details = Some("{\n".to_owned());
            return None;
        }
        let id = line.trim();
        // Anything with spaces is a message, not a model id.
        if !id.is_empty() && !id.contains(char::is_whitespace) {
            self.models.push(model(id.to_owned(), Vec::new()));
        }
        None
    }

    fn exited(&mut self, code: Option<i32>, stderr: Option<&str>) -> Result<Outcome, String> {
        self.finish_details();
        if code == Some(0) {
            *self.table.borrow_mut() = std::mem::take(&mut self.traits);
            Ok(Outcome::Models(std::mem::take(&mut self.models)))
        } else {
            Err(exit_reason(self.agent, code, stderr))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(output: &str) -> Vec<ModelInfo> {
        listed_with_traits(output).0
    }

    fn listed_with_traits(output: &str) -> (Vec<ModelInfo>, HashMap<String, ModelTraits>) {
        let table = ModelTable::default();
        let mut probe = ModelsProbe::new("opencode", table.clone());
        for line in output.lines() {
            assert!(probe.on_line(line).is_none());
        }
        let Ok(Outcome::Models(models)) = probe.exited(Some(0), None) else { panic!("no models") };
        (models, table.take())
    }

    #[test]
    fn one_model_per_line() {
        let models =
            listed("opencode/big-pickle\n\nFetching models from somewhere\nopenai/gpt-x\n");
        let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["opencode/big-pickle", "openai/gpt-x"]);
    }

    #[test]
    fn verbose_details_give_the_effort_levels_in_their_order() {
        let output = r#"opencode/big-pickle
{
  "id": "big-pickle",
  "limit": {
    "context": 200000
  },
  "variants": {}
}
openai/gpt-5.4
{
  "id": "gpt-5.4",
  "capabilities": {
    "input": {
      "image": true
    }
  },
  "variants": {
    "none": {
      "reasoningEffort": "none"
    },
    "low": {
      "reasoningEffort": "low",
      "include": ["reasoning.encrypted_content"]
    },
    "medium": {},
    "high": {},
    "xhigh": {}
  }
}
zai-coding-plan/glm-5.4
{
  "id": "glm-5.4",
  "variants": {
    "low": {},
    "high": {},
    "max": {}
  }
}
"#;
        let (models, traits) = listed_with_traits(output);
        let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["opencode/big-pickle", "openai/gpt-5.4", "zai-coding-plan/glm-5.4"]);
        // The context and whether it looks at images, for the models that say.
        assert_eq!(
            traits,
            HashMap::from([
                (
                    "opencode/big-pickle".to_owned(),
                    ModelTraits { context_window: Some(200_000), images: None }
                ),
                (
                    "openai/gpt-5.4".to_owned(),
                    ModelTraits { context_window: None, images: Some(true) }
                ),
            ])
        );
        assert!(models[0].efforts.is_empty());
        assert_eq!(models[1].efforts, ["none", "low", "medium", "high", "xhigh"]);
        assert_eq!(models[2].efforts, ["low", "high", "max"]);
        assert!(models.iter().all(|m| m.default_effort.is_none()));
    }

    #[test]
    fn details_that_do_not_parse_leave_the_model_without_levels() {
        let models = listed("a/b\n{\n  \"variants\": [1]\n}\nc/d\n{\n  \"id\": \"d\"\n}\n");
        let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a/b", "c/d"]);
        assert!(models.iter().all(|m| m.efforts.is_empty()));
    }

    #[test]
    fn a_version_s_major() {
        assert_eq!(major_version("1.19.4\n"), Some(1));
        assert_eq!(major_version("opencode v2.0.32\n"), Some(2));
        assert_eq!(major_version("2.0.32"), Some(2));
        assert_eq!(major_version("garbage"), None);
        assert_eq!(major_version(""), None);
    }

    #[test]
    fn opencode_2_lists_its_models_as_one_document() {
        // Abridged from `opencode api --standalone GET /api/model` of opencode 2.0.32.
        let output = r#"{"location":{"directory":"/work"},"data":[
            {"id":"big-pickle","providerID":"opencode","name":"Big Pickle",
             "capabilities":{"tools":true,"input":["text"],"output":["text"]},"variants":[],
             "status":"active","enabled":true,"limit":{"context":200000,"output":32000}},
            {"id":"glm-5.3-flash","providerID":"zai-coding-plan",
             "capabilities":{"input":["text","image","video","pdf"]},
             "variants":[{"id":"low","settings":{"reasoningEffort":"low"}},{"id":"high"},{"id":"max"}],
             "enabled":true,"limit":{"context":1000000}},
            {"id":"off","providerID":"x","enabled":false}]}"#;
        let table = ModelTable::default();
        let mut parser = probe(Format::Api, "opencode", table.clone());
        for line in output.lines() {
            assert!(parser.on_line(line).is_none());
        }
        let Ok(Outcome::Models(models)) = parser.exited(Some(0), None) else { panic!("no models") };
        let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["opencode/big-pickle", "zai-coding-plan/glm-5.3-flash"]);
        assert!(models[0].efforts.is_empty());
        assert_eq!(models[1].efforts, ["low", "high", "max"]);
        assert_eq!(
            table.take(),
            HashMap::from([
                (
                    "opencode/big-pickle".to_owned(),
                    ModelTraits { context_window: Some(200_000), images: Some(false) }
                ),
                (
                    "zai-coding-plan/glm-5.3-flash".to_owned(),
                    ModelTraits { context_window: Some(1_000_000), images: Some(true) }
                ),
            ])
        );

        let mut parser = probe(Format::Api, "opencode", ModelTable::default());
        parser.on_line("HTTP 404 Not Found");
        assert!(parser.exited(Some(0), None).is_err());
        assert_eq!(
            parser.exited(Some(1), Some("boom")),
            Err("opencode exited with code 1: boom".into())
        );
    }

    #[test]
    fn a_failed_listing_says_why() {
        let table = ModelTable::default();
        table.borrow_mut().insert("a/b".into(), ModelTraits::default());
        let mut probe = ModelsProbe::new("opencode", table.clone());
        assert_eq!(
            probe.exited(Some(1), Some("not logged in")),
            Err("opencode exited with code 1: not logged in".into())
        );
        assert_eq!(table.borrow().len(), 1, "a failed listing keeps what the last one found");
    }

    const TEST_SUFFIXES: &[EffortSuffix] = &[
        EffortSuffix { id: "-none", name: " (None)", effort: "none" },
        EffortSuffix { id: "-low", name: " (Low)", effort: "low" },
        EffortSuffix { id: "-medium", name: " (Medium)", effort: "medium" },
        EffortSuffix { id: "-high", name: " (High)", effort: "high" },
        EffortSuffix { id: "-xhigh", name: " (XHigh)", effort: "xhigh" },
        EffortSuffix { id: "-xhigh", name: " (Extra)", effort: "xhigh" },
        EffortSuffix { id: "-max", name: " (Max)", effort: "max" },
    ];

    #[test]
    fn tab_separated_listing_groups_effort_variants_and_keeps_distinct_models() {
        let output = "\
gemini-4-neon-high\tGemini 4 Neon (High)
gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)
gemini-4-neon-medium\tGemini 4 Neon (Medium)
gemini-4-neon-low\tGemini 4 Neon (Low)
gemini-pro-orchestrator-neon\tOrchestrator (Neon)
gemini-pro-orchestrator\tOrchestrator (Carbon)
claude-opus-5-5-low\tClaude Opus 5.5 (Low)
claude-opus-5-5-high\tClaude Opus 5.5 (High)
";
        let mut parser = probe(Format::TabSeparated(TEST_SUFFIXES), "agy", ModelTable::default());
        for line in output.lines() {
            assert!(parser.on_line(line).is_none());
        }
        let Ok(Outcome::Models(models)) = parser.exited(Some(0), None) else {
            panic!("expected models");
        };
        assert_eq!(
            models,
            vec![
                ModelInfo {
                    id: "gemini-4-neon".into(),
                    name: "Gemini 4 Neon".into(),
                    description: None,
                    is_default: false,
                    efforts: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
                    default_effort: None,
                },
                ModelInfo {
                    id: "gemini-pro-orchestrator-neon".into(),
                    name: "Orchestrator (Neon)".into(),
                    description: None,
                    is_default: false,
                    efforts: Vec::new(),
                    default_effort: None,
                },
                ModelInfo {
                    id: "gemini-pro-orchestrator".into(),
                    name: "Orchestrator (Carbon)".into(),
                    description: None,
                    is_default: false,
                    efforts: Vec::new(),
                    default_effort: None,
                },
                ModelInfo {
                    id: "claude-opus-5-5".into(),
                    name: "Claude Opus 5.5".into(),
                    description: None,
                    is_default: false,
                    efforts: vec!["low".into(), "high".into()],
                    default_effort: None,
                },
            ]
        );
    }

    #[test]
    fn tab_separated_listing_handles_errors_malformed_lines_duplicates_and_extra_suffix() {
        let mut failing = TabModelsProbe::new("agy", TEST_SUFFIXES);
        failing.on_line("gemini-4-neon\tGemini 4 Neon");
        assert_eq!(
            failing.exited(Some(1), Some("not logged in")),
            Err("agy exited with code 1: not logged in".into())
        );

        let output = "\
no-tab-on-this-line
bad id\tWhitespace In Id
\tEmpty Id
empty-name\t   
gemini-4-neon-xhigh\tGemini 4 Neon (Extra)
gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)
gemini-4-neon-low\tGemini 4 Neon (Low)
gemini-4-neon-low\tGemini 4 Neon (Low)
";
        let mut parser = TabModelsProbe::new("agy", TEST_SUFFIXES);
        for line in output.lines() {
            assert!(parser.on_line(line).is_none());
        }
        let Ok(Outcome::Models(models)) = parser.exited(Some(0), None) else {
            panic!("expected models");
        };
        assert_eq!(
            models,
            vec![ModelInfo {
                id: "gemini-4-neon".into(),
                name: "Gemini 4 Neon".into(),
                description: None,
                is_default: false,
                efforts: vec!["low".into(), "xhigh".into()],
                default_effort: None,
            }]
        );
    }
}
