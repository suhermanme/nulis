//! The built-in language providers: Validate and Beautify for JSON, XML and
//! XSL, YAML, and property lists, Minify for JSON, and the Markdown preview.
//! The algorithms live in `format_tools`, `yaml_tools`, and `plist_tools`;
//! this module only presents them through the `nulis-language` contracts.

use crate::{editor::MAX_MARKDOWN_PREVIEW_BYTES, format_tools, plist_tools, yaml_tools};
use nulis_language::completion::{
    KeywordCompletion, Snippet, SnippetCompletion, WordCompletion, APPLESCRIPT_SNIPPETS,
    BASH_SNIPPETS, C_FAMILY_SNIPPETS, GO_SNIPPETS, HTML_SNIPPETS, JAVASCRIPT_SNIPPETS,
    KOTLIN_SNIPPETS, LUA_SNIPPETS, PERL_SNIPPETS, PHP_SNIPPETS, POWERSHELL_SNIPPETS,
    PYTHON_SNIPPETS, RUBY_SNIPPETS, RUST_SNIPPETS, SQL_SNIPPETS, SWIFT_SNIPPETS,
    VISUAL_BASIC_SNIPPETS, ZIG_SNIPPETS,
};
use nulis_language::indent::{
    Family, RuleIndenter, APPLESCRIPT, BASH, LUA, PLSQL, RUBY, VISUAL_BASIC,
};
use nulis_language::{
    CapabilityKind, CapabilityRegistry, DocumentText, FormatAssessment, FormatMode, FormatOutcome,
    Formatter, PreviewProvider, Provider, ProviderError, ProviderId, ProviderInfo, ProviderOrigin,
    StructureProvider, TextProblem, Validator,
};
use nulis_syntax::LanguageId;
use std::sync::Arc;

fn content(error: format_tools::ToolError) -> ProviderError {
    ProviderError::Content(TextProblem {
        message: error.message,
        offset: error.offset,
    })
}

fn outcome(input: &DocumentText<'_>, formatted: String) -> FormatOutcome {
    if formatted == input.text {
        FormatOutcome::Unchanged
    } else {
        FormatOutcome::Replaced(formatted)
    }
}

/// Validates a document; `Ok(None)` means valid.
type Check = fn(&str) -> Result<(), format_tools::ToolError>;

struct CheckValidator(Check);

impl Validator for CheckValidator {
    fn validate(&self, input: &DocumentText<'_>) -> Result<Option<TextProblem>, ProviderError> {
        Ok((self.0)(input.text).err().map(|error| TextProblem {
            message: error.message,
            offset: error.offset,
        }))
    }
}

struct JsonFormatter;

impl Formatter for JsonFormatter {
    fn modes(&self) -> &[FormatMode] {
        &[FormatMode::Beautify, FormatMode::Compact]
    }

    fn assess(&self, _input: &DocumentText<'_>) -> Result<FormatAssessment, ProviderError> {
        Ok(FormatAssessment::Ready)
    }

    fn format(
        &self,
        input: &DocumentText<'_>,
        mode: FormatMode,
        _accept_loss: bool,
    ) -> Result<FormatOutcome, ProviderError> {
        format_tools::format_json(input.text, mode == FormatMode::Compact)
            .map(|formatted| outcome(input, formatted))
            .map_err(content)
    }
}

/// XML, XSL, and (after its own structure check) property lists: only the
/// whitespace between elements changes.
struct XmlFormatter {
    check: Option<Check>,
}

impl Formatter for XmlFormatter {
    fn modes(&self) -> &[FormatMode] {
        &[FormatMode::Beautify]
    }

    fn assess(&self, _input: &DocumentText<'_>) -> Result<FormatAssessment, ProviderError> {
        Ok(FormatAssessment::Ready)
    }

    fn format(
        &self,
        input: &DocumentText<'_>,
        _mode: FormatMode,
        _accept_loss: bool,
    ) -> Result<FormatOutcome, ProviderError> {
        self.check
            .map_or(Ok(()), |check| check(input.text))
            .and_then(|()| format_tools::format_xml(input.text))
            .map(|formatted| outcome(input, formatted))
            .map_err(content)
    }
}

struct YamlValidator;

impl Validator for YamlValidator {
    fn validate(&self, input: &DocumentText<'_>) -> Result<Option<TextProblem>, ProviderError> {
        Ok(yaml_tools::validate_yaml(input.text)
            .err()
            .map(|error| TextProblem {
                message: error.message,
                offset: error.offset,
            }))
    }
}

/// YAML Beautify rewrites the document from its values, so it may drop
/// comments and expand anchors (asks first), and cannot keep tags (refuses).
struct YamlFormatter;

impl YamlFormatter {
    fn note(features: yaml_tools::YamlFeatures) -> Option<String> {
        if features.tags {
            return Some(
                "Beautify cannot keep YAML tags such as !Ref, so it is not available for this document."
                    .into(),
            );
        }
        let mut losses = Vec::new();
        if features.comments {
            losses.push("removes comments");
        }
        if features.anchors {
            losses.push("writes anchors and aliases (&name, *name) out in full");
        }
        (!losses.is_empty()).then(|| {
            format!(
                "Beautify {}; values and key order are kept, but quoting and number spelling may change.",
                losses.join(" and ")
            )
        })
    }
}

impl Formatter for YamlFormatter {
    fn modes(&self) -> &[FormatMode] {
        &[FormatMode::Beautify]
    }

    fn may_lose_data(&self) -> bool {
        true
    }

    fn assess(&self, input: &DocumentText<'_>) -> Result<FormatAssessment, ProviderError> {
        let features = yaml_tools::validate_yaml(input.text).map_err(content)?;
        Ok(match Self::note(features) {
            Some(note) if features.tags => FormatAssessment::Unavailable(note),
            Some(note) => FormatAssessment::Lossy(note),
            None => FormatAssessment::Ready,
        })
    }

    fn format(
        &self,
        input: &DocumentText<'_>,
        _mode: FormatMode,
        accept_loss: bool,
    ) -> Result<FormatOutcome, ProviderError> {
        let features = yaml_tools::validate_yaml(input.text).map_err(content)?;
        if (features.comments || features.anchors) && !accept_loss && !features.tags {
            return Err(ProviderError::Refused(format!(
                "{} Beautify again and confirm to go ahead.",
                Self::note(features).unwrap_or_default()
            )));
        }
        yaml_tools::format_yaml(input.text)
            .map(|formatted| outcome(input, formatted))
            .map_err(content)
    }
}

/// The mode each structure kind opens in, the first time a document of
/// that kind is shown. The owner may change these; nothing else decides it.
pub(crate) const STRUCTURE_DEFAULTS: &[(&str, &str)] =
    &[("plist", "tree"), ("xml", "raw"), ("bplist", "tree")];

/// The mode a structure kind opens in ("raw" for a kind not in the table).
pub(crate) fn structure_default_mode(kind: &str) -> &'static str {
    STRUCTURE_DEFAULTS
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("raw", |(_, mode)| mode)
}

struct BuiltinStructure(&'static str);

impl StructureProvider for BuiltinStructure {
    fn kind(&self) -> &str {
        self.0
    }

    fn default_mode(&self) -> &str {
        structure_default_mode(self.0)
    }
}

struct MarkdownPreview;

impl PreviewProvider for MarkdownPreview {
    fn kind(&self) -> &'static str {
        "markdown"
    }

    fn max_source_bytes(&self) -> u64 {
        MAX_MARKDOWN_PREVIEW_BYTES
    }
}

fn info(id: &str, kind: CapabilityKind, languages: &[&str], label: &str) -> ProviderInfo {
    ProviderInfo {
        id: ProviderId::new(id).expect("built-in provider ID is valid"),
        origin: ProviderOrigin::Builtin,
        kind,
        languages: languages
            .iter()
            .map(|language| LanguageId::new(*language).expect("built-in language ID is valid"))
            .collect(),
        label: label.into(),
    }
}

/// A registry holding every built-in provider, in the order their labels
/// are listed to the user ("JSON, XML, YAML, and plist").
#[must_use]
#[allow(clippy::too_many_lines)] // One table listing every built-in provider.
pub fn builtin_registry() -> CapabilityRegistry {
    let validate_plist: Check = plist_tools::validate_plist;
    let providers: Vec<(ProviderInfo, Provider)> = vec![
        (
            info(
                "builtin.json.validate",
                CapabilityKind::Diagnostics,
                &["json"],
                "JSON",
            ),
            Provider::Validator(Arc::new(CheckValidator(format_tools::validate_json))),
        ),
        (
            info(
                "builtin.json.format",
                CapabilityKind::Format,
                &["json"],
                "JSON",
            ),
            Provider::Formatter(Arc::new(JsonFormatter)),
        ),
        (
            info(
                "builtin.json.compact",
                CapabilityKind::Compact,
                &["json"],
                "JSON",
            ),
            Provider::Formatter(Arc::new(JsonFormatter)),
        ),
        (
            info(
                "builtin.xml.validate",
                CapabilityKind::Diagnostics,
                &["xml", "xsl"],
                "XML",
            ),
            Provider::Validator(Arc::new(CheckValidator(format_tools::validate_xml))),
        ),
        (
            info(
                "builtin.xml.format",
                CapabilityKind::Format,
                &["xml", "xsl"],
                "XML",
            ),
            Provider::Formatter(Arc::new(XmlFormatter { check: None })),
        ),
        (
            info(
                "builtin.yaml.validate",
                CapabilityKind::Diagnostics,
                &["yaml"],
                "YAML",
            ),
            Provider::Validator(Arc::new(YamlValidator)),
        ),
        (
            info(
                "builtin.yaml.format",
                CapabilityKind::Format,
                &["yaml"],
                "YAML",
            ),
            Provider::Formatter(Arc::new(YamlFormatter)),
        ),
        (
            info(
                "builtin.plist.validate",
                CapabilityKind::Diagnostics,
                &["plist"],
                "plist",
            ),
            Provider::Validator(Arc::new(CheckValidator(validate_plist))),
        ),
        (
            info(
                "builtin.plist.format",
                CapabilityKind::Format,
                &["plist"],
                "plist",
            ),
            Provider::Formatter(Arc::new(XmlFormatter {
                check: Some(validate_plist),
            })),
        ),
        (
            info(
                "builtin.markdown.preview",
                CapabilityKind::Preview,
                &["markdown"],
                "Markdown",
            ),
            Provider::Preview(Arc::new(MarkdownPreview)),
        ),
        (
            info(
                "builtin.plist.structure",
                CapabilityKind::Structure,
                &["plist"],
                "Tree view",
            ),
            Provider::Structure(Arc::new(BuiltinStructure("plist"))),
        ),
        (
            info(
                "builtin.xml.structure",
                CapabilityKind::Structure,
                &["xml"],
                "Tree view",
            ),
            Provider::Structure(Arc::new(BuiltinStructure("xml"))),
        ),
    ];
    let mut registry = CapabilityRegistry::new();
    for (info, provider) in providers
        .into_iter()
        .chain(indentation_providers())
        .chain(completion_providers())
    {
        registry
            .register(info, provider)
            .expect("built-in providers are unique and well formed");
    }
    registry
}

/// Indentation rules per language. Languages not listed keep the current
/// line's indentation on Enter.
#[allow(clippy::too_many_lines)] // One table listing every language's rules.
fn indentation_providers() -> Vec<(ProviderInfo, Provider)> {
    let rules: &[(&str, Family, Option<&'static str>, &[&str])] = &[
        (
            "builtin.brace.indent",
            Family::Brace,
            Some("//"),
            &[
                "c",
                "cpp",
                "csharp",
                "go",
                "java",
                "javascript",
                "jsonc",
                "kotlin",
                "objective-c",
                "php",
                "rust",
                "swift",
                "tsx",
                "typescript",
                "zig",
            ],
        ),
        // Line comments that start with `#`, or none at all: a `//` in a CSS
        // `url()` or a JSON string is not a comment.
        (
            "builtin.hash-brace.indent",
            Family::Brace,
            Some("#"),
            &["perl", "powershell"],
        ),
        (
            "builtin.plain-brace.indent",
            Family::Brace,
            None,
            &["css", "json", "batch"],
        ),
        (
            "builtin.python.indent",
            Family::Python,
            Some("#"),
            &["python"],
        ),
        ("builtin.yaml.indent", Family::Yaml, Some("#"), &["yaml"]),
        (
            "builtin.makefile.indent",
            Family::Makefile,
            Some("#"),
            &["makefile"],
        ),
        (
            "builtin.markup.indent",
            Family::Markup,
            None,
            &["html", "xml", "xsl", "plist"],
        ),
        (
            "builtin.ruby.indent",
            Family::Keywords(&RUBY),
            Some("#"),
            &["ruby"],
        ),
        (
            "builtin.lua.indent",
            Family::Keywords(&LUA),
            Some("--"),
            &["lua"],
        ),
        (
            "builtin.bash.indent",
            Family::Keywords(&BASH),
            Some("#"),
            &["bash"],
        ),
        (
            "builtin.vb.indent",
            Family::Keywords(&VISUAL_BASIC),
            Some("'"),
            &["vb", "vbscript"],
        ),
        (
            "builtin.plsql.indent",
            Family::Keywords(&PLSQL),
            Some("--"),
            &["plsql"],
        ),
        (
            "builtin.applescript.indent",
            Family::Keywords(&APPLESCRIPT),
            Some("--"),
            &["applescript"],
        ),
    ];
    rules
        .iter()
        .map(|(id, family, comment, languages)| {
            (
                info(id, CapabilityKind::Indentation, languages, "Indentation"),
                Provider::Indent(Arc::new(RuleIndenter {
                    family: *family,
                    line_comment: *comment,
                })),
            )
        })
        .collect()
}

/// Words from the document for every language, plus each language's
/// keywords and snippets where it has them.
fn completion_providers() -> Vec<(ProviderInfo, Provider)> {
    let languages = nulis_syntax::LanguageRegistry::with_builtins();
    let descriptors = languages.descriptors();
    let all: Vec<&str> = descriptors
        .iter()
        .map(|descriptor| descriptor.id.as_str())
        .collect();
    let mut providers = vec![(
        info(
            "builtin.words.completion",
            CapabilityKind::Completion,
            &all,
            "Words",
        ),
        Provider::Completion(Arc::new(WordCompletion)),
    )];
    for descriptor in &descriptors {
        if let Some(vocabulary) = languages.vocabulary(&descriptor.id) {
            let id = format!("builtin.{}.keywords", descriptor.id.as_str());
            providers.push((
                info(
                    &id,
                    CapabilityKind::Completion,
                    &[descriptor.id.as_str()],
                    "Keywords",
                ),
                Provider::Completion(Arc::new(KeywordCompletion { vocabulary })),
            ));
        }
    }
    let snippets: &[(&str, &'static [Snippet], &[&str])] = &[
        ("rust", RUST_SNIPPETS, &["rust"]),
        (
            "javascript",
            JAVASCRIPT_SNIPPETS,
            &["javascript", "typescript", "tsx"],
        ),
        ("python", PYTHON_SNIPPETS, &["python"]),
        ("go", GO_SNIPPETS, &["go"]),
        (
            "c-family",
            C_FAMILY_SNIPPETS,
            &["c", "cpp", "csharp", "java", "objective-c"],
        ),
        ("swift", SWIFT_SNIPPETS, &["swift"]),
        ("zig", ZIG_SNIPPETS, &["zig"]),
        ("kotlin", KOTLIN_SNIPPETS, &["kotlin"]),
        ("php", PHP_SNIPPETS, &["php"]),
        ("powershell", POWERSHELL_SNIPPETS, &["powershell"]),
        ("perl", PERL_SNIPPETS, &["perl"]),
        ("vb", VISUAL_BASIC_SNIPPETS, &["vb", "vbscript"]),
        ("applescript", APPLESCRIPT_SNIPPETS, &["applescript"]),
        ("html", HTML_SNIPPETS, &["html"]),
        ("sql", SQL_SNIPPETS, &["sql", "mysql", "plsql"]),
        ("bash", BASH_SNIPPETS, &["bash"]),
        ("ruby", RUBY_SNIPPETS, &["ruby"]),
        ("lua", LUA_SNIPPETS, &["lua"]),
    ];
    for (name, list, languages) in snippets {
        providers.push((
            info(
                &format!("builtin.{name}.snippets"),
                CapabilityKind::Completion,
                languages,
                "Snippets",
            ),
            Provider::Completion(Arc::new(SnippetCompletion { snippets: list })),
        ));
    }
    providers
}
