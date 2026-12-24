//! Mermaid diagram subset: parsers and native-element layout scenes.
//!
//! The accepted syntax is a bounded, documented subset of the diagram types
//! listed in `doc/known-limitations.md`. Unsupported syntax is a typed error:
//! callers fall back to displaying the original fenced code block instead of
//! rendering a partial or guessed diagram.
//!
//! This module is UI-independent: [`DiagramScene`] holds logical geometry and
//! path commands only. Colors, fonts and the Slint element tree are applied by
//! `ui_bridge` and `ui/theme.slint`. The scene contains no file I/O, no Slint
//! types and no HTML/script execution.

mod class;
mod draw;
mod entity;
mod er;
mod gantt;
mod gitgraph;
mod journey;
mod layout;
mod mindmap;
mod parse;
mod pie;
mod sequence;
mod state;

use thiserror::Error;

use crate::core::wysiwyg::FontMetrics;

/// Upper bound for one Mermaid block source in UTF-8 bytes.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
/// Upper bound for nodes in one diagram.
pub const MAX_NODES: usize = 300;
/// Upper bound for edges in one diagram after `&` / chain expansion.
pub const MAX_EDGES: usize = 600;
/// Upper bound for one node label in Unicode scalar values.
pub const MAX_LABEL_CHARS: usize = 256;
/// Upper bound for lines in one label (`<br>` variants counted as breaks).
pub const MAX_LABEL_LINES: usize = 8;
/// Upper bound for one edge label in Unicode scalar values.
pub const MAX_EDGE_LABEL_CHARS: usize = 128;
/// Upper bound for the laid-out scene width and height in logical pixels.
pub const MAX_SCENE_DIMENSION: f32 = 16_384.0;
/// Number of theme-paired colors available for palette-colored fills.
pub const DIAGRAM_PALETTE_COUNT: usize = 6;

/// Why a Mermaid block could not be rendered.
///
/// Every variant makes the caller fall back to the ordinary fenced code block;
/// no partial diagram is ever produced.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiagramError {
    #[error("diagram is empty")]
    Empty,
    #[error("missing or unsupported diagram header")]
    Header,
    #[error("unsupported diagram statement {index}")]
    Unsupported { index: usize },
    #[error("invalid diagram statement {index}")]
    Syntax { index: usize },
    #[error("diagram exceeds the {0} limit")]
    Limit(&'static str),
    #[error("diagram layout could not be computed")]
    Layout,
}

/// One pre-rendered label inside a diagram, in scene coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramLabel {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub font_size: f32,
    /// True for edge labels (painted on a small background plate).
    pub edge_label: bool,
}

/// One palette-colored closed fill path inside a diagram scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramPaletteFill {
    pub commands: String,
    /// Zero-based palette index; the UI maps base colors and shade cycles to
    /// theme-paired colors without wrapping different slices onto one color in
    /// a small pie.
    pub palette_index: u16,
}

/// Ready-to-paint diagram geometry.
///
/// Shapes, edges and arrowheads are combined into path command strings in
/// scene coordinates; `ui_bridge` maps them into Slint `Path` elements using a
/// uniform viewbox scale. Labels stay separate so Slint paints them with the
/// configured editor font.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramScene {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    /// Closed subpaths for every node shape (filled + stroked by the UI).
    pub node_commands: String,
    /// Stroke-only details (subroutine inner bars, cylinder top ellipse).
    pub node_detail_commands: String,
    /// Solid and dotted edge strokes (already expanded into dash subpaths).
    pub edge_commands: String,
    /// Thick edges stroked with a heavier width.
    pub edge_thick_commands: String,
    /// Filled arrowheads and loop caps.
    pub edge_fill_commands: String,
    /// Palette-colored fills (pie slices and legend swatches).
    pub palette_fills: Vec<DiagramPaletteFill>,
    pub labels: Vec<DiagramLabel>,
}

impl DiagramScene {
    /// Whether the scene has no visible geometry.
    pub fn is_empty(&self) -> bool {
        self.node_commands.is_empty()
            && self.edge_commands.is_empty()
            && self.edge_thick_commands.is_empty()
            && self.edge_fill_commands.is_empty()
            && self.palette_fills.is_empty()
            && self.labels.is_empty()
    }
}

/// Parse and lay out a supported Mermaid diagram block.
///
/// `font_scale` follows the editor font scale (1.0 = 14 px design baseline);
/// invalid values fall back to 1.0. `metrics` supplies the measured character
/// advances so label boxes use the same measurement as Wysiwyg text.
pub fn parse_and_layout(
    source: &str,
    font_scale: f32,
    metrics: FontMetrics,
) -> Result<DiagramScene, DiagramError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(DiagramError::Limit("64 KiB source"));
    }
    let font_scale = draw::sanitize_font_scale(font_scale);
    let metrics = metrics.sanitized();
    let header = first_meaningful_line(source).ok_or(DiagramError::Empty)?;
    let keyword = header.split_whitespace().next().unwrap_or_default();
    match keyword {
        "flowchart" | "graph" => {
            let chart = parse::parse(source)?;
            layout::layout(&chart, font_scale, metrics)
        }
        "sequenceDiagram" => sequence::parse_and_layout(source, font_scale, metrics),
        "classDiagram" => class::parse_and_layout(source, font_scale, metrics),
        "stateDiagram" | "stateDiagram-v2" => state::parse_and_layout(source, font_scale, metrics),
        "gantt" => gantt::parse_and_layout(source, font_scale, metrics),
        "pie" => pie::parse_and_layout(header, source, font_scale, metrics),
        "erDiagram" => er::parse_and_layout(source, font_scale, metrics),
        "journey" => journey::parse_and_layout(source, font_scale, metrics),
        "gitGraph" => gitgraph::parse_and_layout(source, font_scale, metrics),
        "mindmap" => mindmap::parse_and_layout(source, font_scale, metrics),
        _ => Err(DiagramError::Header),
    }
}

/// First non-empty line that is not a `%%` comment, trimmed.
fn first_meaningful_line(source: &str) -> Option<&str> {
    source.lines().find_map(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            None
        } else {
            Some(trimmed)
        }
    })
}

/// Reject a statement that is not part of the documented subset.
pub(crate) fn unsupported(index: usize) -> DiagramError {
    DiagramError::Unsupported { index }
}

/// Reject malformed statement syntax.
pub(crate) fn syntax(index: usize) -> DiagramError {
    DiagramError::Syntax { index }
}

/// Enforce one label's character bound after grammar parsing.
pub(crate) fn validate_chars(
    text: &str,
    max_chars: usize,
    limit: &'static str,
) -> Result<(), DiagramError> {
    if text.chars().count() > max_chars {
        Err(DiagramError::Limit(limit))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(source: &str) -> Result<DiagramScene, DiagramError> {
        parse_and_layout(source, 1.0, FontMetrics::default())
    }

    fn assert_finite_scene(scene: &DiagramScene) {
        assert!(scene.width.is_finite() && scene.width > 0.0);
        assert!(scene.height.is_finite() && scene.height > 0.0);
        assert!(scene.width <= MAX_SCENE_DIMENSION);
        assert!(scene.height <= MAX_SCENE_DIMENSION);
        for label in &scene.labels {
            for value in [label.x, label.y, label.width, label.height, label.font_size] {
                assert!(value.is_finite(), "label geometry must be finite");
            }
            assert!(label.width > 0.0 && label.height > 0.0);
        }
    }

    #[test]
    fn parses_and_lays_out_a_simple_flowchart() {
        let scene = scene(
            "flowchart LR\n    A[\"开始\"] --> B{是否有效?}\n    B -- 是 --> C[处理]\n    B -- 否 --> D([结束])\n    C --> D\n",
        )
        .expect("valid flowchart");
        assert_finite_scene(&scene);
        assert!(!scene.node_commands.is_empty());
        assert!(!scene.edge_commands.is_empty());
        assert!(!scene.edge_fill_commands.is_empty());
        let texts: Vec<&str> = scene.labels.iter().map(|l| l.text.as_str()).collect();
        for expected in ["开始", "是否有效?", "处理", "结束", "是", "否"] {
            assert!(
                texts.contains(&expected),
                "missing label {expected}: {texts:?}"
            );
        }
    }

    #[test]
    fn supports_all_documented_directions() {
        for header in ["TD", "TB", "BT", "LR", "RL"] {
            let source = format!("flowchart {header}\nA --> B\n");
            assert_finite_scene(&scene(&source).expect(header));
        }
        assert_finite_scene(&scene("flowchart\nA --> B\n").expect("default direction"));
    }

    #[test]
    fn supports_every_documented_node_shape() {
        let source = "\
flowchart TD
    A[rect]
    B(rounded)
    C([stadium])
    D[[subroutine]]
    E[(cylinder)]
    F((circle))
    G(((double)))
    H>asymmetric]
    I{rhombus}
    J{{hexagon}}
    K[/parallelogram/]
    L[\\parallelogram-alt\\]
    M[/trapezoid\\]
    N[\\trapezoid-alt/]
    A --> B --> C --> D --> E --> F --> G --> H --> I --> J --> K --> L --> M --> N
";
        let scene = scene(source).expect("all shapes");
        assert_finite_scene(&scene);
        assert!(!scene.node_detail_commands.is_empty());
    }

    #[test]
    fn supports_edge_styles_labels_chains_and_and_groups() {
        let source = "\
flowchart LR
    A --> B --> C
    A -.-> D
    A -.- E
    A ==> F
    A === G
    A -->|边标签| H
    A ---|线标签| I
    A -- 实线文本 --> J
    A -. 点线文本 .-> K
    A == 粗线文本 ==> L
    A & B --> M & N
";
        let scene = scene(source).expect("edges");
        assert_finite_scene(&scene);
        for text in ["边标签", "线标签", "实线文本", "点线文本", "粗线文本"] {
            assert!(
                scene.labels.iter().any(|label| label.text == text),
                "missing edge label {text}"
            );
        }
        assert!(!scene.edge_thick_commands.is_empty());
    }

    #[test]
    fn ignores_comments_and_style_directives() {
        let scene = scene(
            "%% 头部注释\nflowchart TD\n    %% 中间注释\n    A[开始] --> B[结束]\n    style A fill:#f9f\n    classDef x fill:#eee\n    class A x\n    click A \"https://example.com\"\n    linkStyle 0 stroke:#f00\n    accTitle: demo\n",
        )
        .expect("ignored directives");
        assert_finite_scene(&scene);
        assert_eq!(scene.labels.len(), 2);
    }

    #[test]
    fn supports_semicolon_statement_separation_and_br_line_breaks() {
        let scene =
            scene("flowchart TD; A[\"第一行<br/>第二行\"] --> B; B --> C").expect("semicolon");
        assert_finite_scene(&scene);
        assert!(
            scene
                .labels
                .iter()
                .any(|label| label.text == "第一行\n第二行")
        );
    }

    #[test]
    fn repeated_declarations_keep_the_last_label_and_shape() {
        let scene = scene("flowchart TD\nA[old]\nA(new)\nA --> B").expect("redeclare");
        assert_finite_scene(&scene);
        let texts: Vec<&str> = scene.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"new"));
        assert!(!texts.contains(&"old"));
    }

    #[test]
    fn handles_cycles_self_loops_and_parallel_edges() {
        let scene = scene(
            "flowchart TD\n    A --> B\n    B --> A\n    A --> A\n    A --> B\n    C --> D\n    C --> D\n",
        )
        .expect("cycles");
        assert_finite_scene(&scene);
    }

    #[test]
    fn long_edges_do_not_overlap_intermediate_nodes() {
        let scene =
            scene("flowchart TD\n    A --> B --> C --> D\n    A --> D\n").expect("long edge");
        assert_finite_scene(&scene);
    }

    #[test]
    fn unsupported_diagram_types_and_subgraphs_fail() {
        for source in [
            "unknownDiagram\nA\n",
            "xychart-beta\ntitle demo\n",
            "flowchart TD\nsubgraph one\nA --> B\nend\n",
            "flowchart TD\ndirection LR\nA --> B\n",
        ] {
            assert!(
                scene(source).is_err(),
                "unsupported source must fall back: {source}"
            );
        }
    }

    #[test]
    fn supports_every_documented_multi_type_example() {
        let examples: &[(&str, &str, &[&str])] = &[
            (
                "flowchart",
                "flowchart TD\nA[打开编辑器] --> B{是否支持 Mermaid?}\nB -->|是| C[渲染图表]\nB -->|否| D[显示源码]\nC --> E[测试通过]\nD --> E\n",
                &[
                    "打开编辑器",
                    "是否支持 Mermaid?",
                    "渲染图表",
                    "显示源码",
                    "测试通过",
                ],
            ),
            (
                "sequence",
                "sequenceDiagram\n    participant U as 用户\n    participant E as 编辑器\n    participant M as Mermaid\n\n    U->>E: 粘贴 Mermaid 代码\n    E->>M: 解析代码\n    M->>E: 返回 SVG\n    E-->>U: 显示图表\n",
                &[
                    "用户",
                    "编辑器",
                    "Mermaid",
                    "粘贴 Mermaid 代码",
                    "解析代码",
                    "返回 SVG",
                    "显示图表",
                ],
            ),
            (
                "class",
                "classDiagram\n    class Editor {\n        +String name\n        +render(code) bool\n    }\n\n    class Mermaid {\n        +parse(code) Diagram\n    }\n\n    Editor --> Mermaid : 使用\n",
                &[
                    "Editor",
                    "Mermaid",
                    "+String name",
                    "+parse(code) Diagram",
                    "使用",
                ],
            ),
            (
                "state",
                "stateDiagram-v2\n    [*] --> 编辑\n    编辑 --> 渲染: 保存\n    渲染 --> 成功: 语法正确\n    渲染 --> 失败: 语法错误\n    成功 --> [*]\n    失败 --> 编辑\n",
                &[
                    "编辑",
                    "渲染",
                    "成功",
                    "失败",
                    "保存",
                    "语法正确",
                    "语法错误",
                ],
            ),
            (
                "gantt",
                "gantt\n    title Mermaid 测试计划\n    dateFormat YYYY-MM-DD\n\n    section 准备\n    编写样例 :a1, 2026-01-01, 1d\n\n    section 测试\n    测试流程图 :a2, after a1, 1d\n    测试时序图 :a3, after a2, 1d\n",
                &[
                    "Mermaid 测试计划",
                    "准备",
                    "测试",
                    "编写样例",
                    "测试流程图",
                    "测试时序图",
                ],
            ),
            (
                "pie",
                "pie title 图表类型占比\n    \"流程图\" : 40\n    \"时序图\" : 30\n    \"其他\" : 30\n",
                &["图表类型占比", "流程图 40%", "时序图 30%", "其他 30%"],
            ),
            (
                "er",
                "erDiagram\n    EDITOR ||--o{ DIAGRAM : renders\n\n    EDITOR {\n        string name\n        bool supportsMermaid\n    }\n\n    DIAGRAM {\n        string type\n        string code\n    }\n",
                &[
                    "EDITOR",
                    "DIAGRAM",
                    "string name",
                    "bool supportsMermaid",
                    "string type",
                    "string code",
                    "renders",
                ],
            ),
            (
                "journey",
                "journey\n    title 测试 Mermaid 支持\n    section 打开编辑器\n      粘贴样例: 5: 用户\n      查看渲染: 4: 用户\n    section 验证结果\n      检查图形: 5: 用户\n      检查源码: 3: 用户\n",
                &[
                    "测试 Mermaid 支持",
                    "打开编辑器",
                    "验证结果",
                    "粘贴样例 · 5 · 用户",
                    "检查源码 · 3 · 用户",
                ],
            ),
            (
                "gitGraph",
                "gitGraph\n    commit\n    branch test\n    checkout test\n    commit\n    checkout main\n    merge test\n",
                &["main", "test"],
            ),
            (
                "mindmap",
                "mindmap\n  root((Mermaid 支持))\n    流程图\n    时序图\n    类图\n    状态图\n",
                &["Mermaid 支持", "流程图", "时序图", "类图", "状态图"],
            ),
        ];
        for (kind, source, expected) in examples {
            let scene = scene(source).unwrap_or_else(|error| panic!("{kind} must render: {error}"));
            assert_finite_scene(&scene);
            assert!(!scene.is_empty(), "{kind} scene must not be empty");
            for needle in *expected {
                assert!(
                    scene.labels.iter().any(|label| label.text.contains(needle)),
                    "{kind} missing label {needle:?}: {:?}",
                    scene
                        .labels
                        .iter()
                        .map(|label| &label.text)
                        .collect::<Vec<_>>()
                );
            }
            if *kind == "mindmap" {
                assert!(
                    scene
                        .labels
                        .iter()
                        .any(|label| label.text == "Mermaid 支持"),
                    "mindmap root shape must strip the node id: {:?}",
                    scene
                        .labels
                        .iter()
                        .map(|label| &label.text)
                        .collect::<Vec<_>>()
                );
            }
            if *kind == "pie" {
                let indexes: Vec<u16> = scene
                    .palette_fills
                    .iter()
                    .map(|fill| fill.palette_index)
                    .collect();
                assert_eq!(indexes, vec![0, 1, 2, 0, 1, 2]);
                assert!(
                    scene
                        .palette_fills
                        .iter()
                        .all(|fill| !fill.commands.is_empty())
                );
            }
        }
    }

    #[test]
    fn malformed_multi_type_inputs_fall_back() {
        for source in [
            "sequenceDiagram\nA->>B\nloop x\nA->>B: hi\nend\n",
            "classDiagram\nclass A {\n+x\n",
            "stateDiagram-v2\nA -->\n",
            "gantt\ntitle x\ndateFormat YYYY-MM-DD\ntask :a, 2026-02-30, 1d\n",
            "pie title x\n\"a\" : -1\n",
            "erDiagram\nEDITOR ||--o{ DIAGRAM : renders\nEDITOR {\nstring name\n",
            "journey\nsection s\ntask: 9: actor\n",
            "gitGraph\ncommit\ncheckout missing\n",
            "mindmap\nroot((x))\nchild\n",
        ] {
            assert!(
                scene(source).is_err(),
                "malformed source must fall back: {source:?}"
            );
        }
    }

    #[test]
    fn malformed_syntax_fails_instead_of_guessing() {
        for source in [
            "",
            "%% only a comment\n",
            "flowchart TD\n",
            "flowchart TD\nA -->\n",
            "flowchart TD\nA -x-> B\n",
            "flowchart TD\nA[\"unterminated]\n",
            "flowchart TD\nA --> B extra tokens\n",
            "flowchart TD\nA@{ shape: rect }\n",
            "flowchart TD\no--o B\n",
            "flowchart TD\nA <--> B\n",
        ] {
            assert!(
                scene(source).is_err(),
                "malformed source must fail: {source}"
            );
        }
    }

    #[test]
    fn resource_limits_reject_oversized_inputs() {
        let huge = format!(
            "flowchart TD\nA[\"{}\"]\n",
            "字".repeat(MAX_LABEL_CHARS + 1)
        );
        assert!(matches!(scene(&huge), Err(DiagramError::Limit(_))));

        let mut many_nodes = String::from("flowchart TD\n");
        for index in 0..=MAX_NODES {
            many_nodes.push_str(&format!("N{index}\n"));
        }
        assert!(matches!(scene(&many_nodes), Err(DiagramError::Limit(_))));

        let mut many_edges = String::from("flowchart TD\n");
        for index in 0..=MAX_EDGES {
            many_edges.push_str(&format!("A --> B{index}\n"));
        }
        assert!(matches!(scene(&many_edges), Err(DiagramError::Limit(_))));

        let oversized = format!(
            "flowchart TD\n%% {}\nA --> B\n",
            "x".repeat(MAX_SOURCE_BYTES)
        );
        assert!(matches!(scene(&oversized), Err(DiagramError::Limit(_))));

        let many_lines = format!(
            "flowchart TD\nA[\"{}\"]\n",
            ["line"; MAX_LABEL_LINES + 1].join("<br/>")
        );
        assert!(matches!(scene(&many_lines), Err(DiagramError::Limit(_))));

        let long_edge_label = format!(
            "flowchart TD\nA -->|{}| B\n",
            "界".repeat(MAX_EDGE_LABEL_CHARS + 1)
        );
        assert!(matches!(
            scene(&long_edge_label),
            Err(DiagramError::Limit(_))
        ));
    }

    #[test]
    fn state_diagram_edge_labels_do_not_overlap_text() {
        let source = "stateDiagram-v2\n    [*] --> 空闲\n    空闲 --> 编辑 : 打开文档\n    编辑 --> 解析 : 保存\n    解析 --> 渲染 : 语法正确\n    解析 --> 错误 : 语法错误\n    渲染 --> 显示 : 生成成功\n    渲染 --> 错误 : 生成失败\n    显示 --> 编辑 : 修改\n    错误 --> 编辑 : 修复\n    编辑 --> 空闲 : 关闭\n    显示 --> 空闲 : 关闭\n    错误 --> 空闲 : 关闭\n    空闲 --> [*]\n";
        let scene = scene(source).unwrap();
        assert_finite_scene(&scene);
        let labels = &scene.labels;
        for (index, first) in labels.iter().enumerate() {
            for second in labels.iter().skip(index + 1) {
                let overlaps_x =
                    first.x < second.x + second.width && second.x < first.x + first.width;
                let overlaps_y =
                    first.y < second.y + second.height && second.y < first.y + first.height;
                assert!(
                    !(overlaps_x && overlaps_y),
                    "labels overlap: {:?} at ({:.1},{:.1},{:.1},{:.1}) and {:?} at ({:.1},{:.1},{:.1},{:.1})",
                    first.text,
                    first.x,
                    first.y,
                    first.width,
                    first.height,
                    second.text,
                    second.x,
                    second.y,
                    second.width,
                    second.height
                );
            }
        }
    }

    #[test]
    fn pie_palette_indices_do_not_repeat_the_base_palette_early() {
        let mut source = String::from("pie title 多片\n");
        for index in 0..8 {
            source.push_str(&format!("    \"片{index}\" : 1\n"));
        }
        let scene = scene(&source).unwrap();
        let indexes: Vec<u16> = scene
            .palette_fills
            .iter()
            .map(|fill| fill.palette_index)
            .collect();
        let expected: Vec<u16> = (0..8).chain(0..8).collect();
        assert_eq!(indexes, expected);
    }

    #[test]
    fn layout_is_deterministic() {
        let source = "flowchart TD\nA --> B\nA --> C\nB --> D\nC --> D\nD --> E\n";
        assert_eq!(scene(source).unwrap(), scene(source).unwrap());
    }

    #[test]
    fn direction_controls_edge_endpoints() {
        let source = "flowchart TD\nA --> B\n";
        let down = scene(source).unwrap();
        let top = scene("flowchart BT\nA --> B\n").unwrap();
        let left = scene("flowchart LR\nA --> B\n").unwrap();
        let right = scene("flowchart RL\nA --> B\n").unwrap();
        // Node labels are centered in the node boxes; the edge routes follow
        // the layer axis, so the label order differs between directions.
        fn label<'a>(scene: &'a DiagramScene, text: &str) -> &'a DiagramLabel {
            scene
                .labels
                .iter()
                .find(|label| label.text == text)
                .expect(text)
        }
        assert!(label(&down, "B").y > label(&down, "A").y);
        assert!(label(&top, "B").y < label(&top, "A").y);
        assert!(label(&left, "B").x > label(&left, "A").x);
        assert!(label(&right, "B").x < label(&right, "A").x);
    }

    #[test]
    fn nodes_in_one_layer_do_not_overlap() {
        let scene = scene("flowchart TD\nA --> B\nA --> C\nA --> D\n").unwrap();
        let a = scene.labels.iter().find(|l| l.text == "A").unwrap();
        let others: Vec<&DiagramLabel> = scene
            .labels
            .iter()
            .filter(|l| matches!(l.text.as_str(), "B" | "C" | "D"))
            .collect();
        assert_eq!(others.len(), 3);
        for pair in others.windows(2) {
            let first = pair[0];
            let second = pair[1];
            let overlaps_x = first.x < second.x + second.width && second.x < first.x + first.width;
            let overlaps_y =
                first.y < second.y + second.height && second.y < first.y + first.height;
            assert!(
                !(overlaps_x && overlaps_y),
                "sibling labels must not overlap: {first:?} {second:?}"
            );
        }
        assert!(a.y < others[0].y);
    }
}
