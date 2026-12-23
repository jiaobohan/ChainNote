//! Runtime UI language and Rust-side message catalog.
//!
//! Source strings are English. `tr()` and `trf()` provide the Simplified
//! Chinese translation selected by the settings language; unknown strings fall
//! back to the English source instead of showing an empty message. The global
//! language is process-wide because the Slint UI and the controller share one
//! visible language.

use std::sync::atomic::{AtomicU8, Ordering};

/// Persisted language choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// Follow the operating-system locale.
    #[default]
    System,
    /// Simplified Chinese.
    ZhCn,
    /// English (the source language).
    En,
}

/// Language actually used for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLanguage {
    ZhCn,
    En,
}

impl Language {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::ZhCn => "zh_CN",
            Self::En => "en",
        }
    }

    /// Numeric value consumed by the Slint settings dialog.
    pub const fn as_slint_mode(self) -> i32 {
        match self {
            Self::System => 0,
            Self::ZhCn => 1,
            Self::En => 2,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "system" | "auto" => Some(Self::System),
            "zh" | "zh_cn" | "zh_hans" | "zh_hans_cn" => Some(Self::ZhCn),
            "en" | "en_us" | "en_gb" => Some(Self::En),
            _ => None,
        }
    }

    pub fn resolve(self) -> ResolvedLanguage {
        match self {
            Self::ZhCn => ResolvedLanguage::ZhCn,
            Self::En => ResolvedLanguage::En,
            Self::System => match sys_locale::get_locale().as_deref() {
                Some(locale) if is_chinese_locale(locale) => ResolvedLanguage::ZhCn,
                _ => ResolvedLanguage::En,
            },
        }
    }
}

impl ResolvedLanguage {
    /// Directory name used by the bundled Slint gettext catalogs.
    pub const fn slint_tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh_CN",
            Self::En => "en",
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::ZhCn => 0,
            Self::En => 1,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::En,
            _ => Self::ZhCn,
        }
    }
}

fn is_chinese_locale(locale: &str) -> bool {
    locale
        .split(['-', '_', '@'])
        .next()
        .is_some_and(|base| base.eq_ignore_ascii_case("zh"))
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Select the language for the current process. The default is Simplified
/// Chinese so unit tests and headless tools are deterministic; the app calls
/// this with the resolved settings value at startup.
pub fn set_language(language: ResolvedLanguage) {
    CURRENT.store(language.code(), Ordering::Relaxed);
}

pub fn language() -> ResolvedLanguage {
    ResolvedLanguage::from_code(CURRENT.load(Ordering::Relaxed))
}

fn translate(language: ResolvedLanguage, source: &'static str) -> &'static str {
    match language {
        ResolvedLanguage::En => source,
        ResolvedLanguage::ZhCn => zh_cn(source),
    }
}

/// Translate a static English source string.
pub fn tr(source: &'static str) -> &'static str {
    translate(language(), source)
}

fn format_message(
    language: ResolvedLanguage,
    source: &'static str,
    args: &[(&str, String)],
) -> String {
    let template = translate(language, source);
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        output.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            output.push_str(&rest[open..]);
            return output;
        };
        let name = &rest[open + 1..open + close];
        if let Some((_, value)) = args.iter().find(|(key, _)| *key == name) {
            output.push_str(value);
        } else {
            output.push_str(&rest[open..=open + close]);
        }
        rest = &rest[open + close + 1..];
    }
    output.push_str(rest);
    output
}

/// Translate a source string and replace named `{name}` placeholders.
pub fn trf(source: &'static str, args: &[(&str, String)]) -> String {
    format_message(language(), source, args)
}

fn zh_cn(source: &'static str) -> &'static str {
    match source {
        "(empty)" => "(空)",
        "(Untitled heading)" => "(无标题)",
        "A table must keep at least one column; switch to Source to delete the whole table." => {
            "表格至少保留一列；请切换到源码模式删除整张表。"
        }
        "All folders for the current tab are already collapsed; there is no parent folder to collapse." => {
            "当前标签所在目录已全部折叠，没有可折叠的上级目录。"
        }
        "Already in that folder" => "已经位于该文件夹中",
        "assets exists but is not a directory: {path}" => "assets 已存在但不是文件夹：{path}",
        "Cannot apply block formatting in a table cell; use Tab to move between cells or switch to Source." => {
            "表格单元格内不能应用块级格式；请用 Tab 在单元格间移动，或切换到源码模式。"
        }
        "Cannot apply list/quote block formatting inside a code block; leave the code block first." => {
            "代码块内不能应用列表/引用等块级格式；请先退出代码块。"
        }
        "Cannot delete a root directory or drive" => "无法删除根目录或盘符",
        "Cannot delete: {count} open files have unsaved changes; save or close them first." => {
            "无法删除：{count} 个已打开文件有未保存修改，请先保存或关闭。"
        }
        "Cannot indent inside a table cell; use Tab to move between cells." => {
            "表格单元格内不能缩进；请用 Tab 在单元格间移动。"
        }
        "Cannot indent while read-only" => "只读状态下不能缩进",
        "Indenting before a Markdown marker may change the block type" => {
            "在 Markdown 标记前插入缩进可能改变块类型"
        }
        "No indentation to remove" => "当前行没有可移除的缩进",
        "Already at the last table cell" => "已在表格最后一个单元格",
        "Already at the first table cell" => "已在表格第一个单元格",
        "Settings field editor.indent_width is invalid; restored default {default}" => {
            "设置字段 editor.indent_width 无效；已恢复默认值 {default}"
        }
        "Cannot insert link: only http, https, mailto, existing file or folder paths, and heading anchors are supported." => {
            "无法插入链接：仅支持 http、https、mailto、已存在的文件或文件夹路径和标题锚点。"
        }
        "Cannot insert link: select text or enter link text first." => {
            "无法插入链接：请先选择文字或输入链接文字。"
        }
        "Cannot copy a folder into itself or its subfolder" => "不能将文件夹复制到自己或子文件夹中",
        "Cannot move a folder into itself or its subfolder" => "不能将文件夹移动到自己或子文件夹中",
        "Cannot paste an item into itself" => "不能将条目粘贴到其自身中",
        "Cannot open link: only http, https, and mailto are supported." => {
            "无法打开链接：仅支持 http、https 和 mailto 协议。"
        }
        "Child nodes" => "子节点",
        "Clipboard image data is invalid" => "剪贴板图片数据无效",
        "Clipboard image dimensions are invalid" => "剪贴板图片尺寸无效",
        "Clipboard is unavailable: {error}" => "剪贴板不可用：{error}",
        "Close" => "关闭",
        "Could not check whether the file changed on disk: {path}." => {
            "无法检查磁盘文件是否被外部修改：{path}。"
        }
        "Could not compute a relative path." => "无法计算相对路径。",
        "Could not copy image to {path}: {source}" => "无法复制图片到 {path}：{source}",
        "Could not encode clipboard image: {error}" => "无法编码剪贴板图片：{error}",
        "Could not copy to {path}: {error}" => "无法复制到 {path}：{error}",
        "Could not create image directory {path}: {source}" => "无法创建图片目录 {path}：{source}",
        "Could not create {path}: {source}" => "无法创建 {path}：{source}",
        "Could not decode image (PNG, JPEG, GIF, WebP, BMP, ICO, and SVG are supported)" => {
            "无法解码图片（支持 PNG、JPEG、GIF、WebP、BMP、ICO、SVG）"
        }
        "Could not delete recovery snapshot: {error}" => "删除恢复快照失败：{error}",
        "Could not delete {path}: {source}" => "无法删除 {path}：{source}",
        "Could not determine the file name" => "无法确定文件名",
        "Could not determine the trash file name" => "无法确定回收站文件名",
        "Could not expand folder: {error}" => "无法展开文件夹：{error}",
        "Could not expand the active file's folder: {error}" => "无法展开活动文件所在目录：{error}",
        "Could not find an available image file name in {dir}: {name}" => {
            "无法在 {dir} 中找到可用的图片文件名：{name}"
        }
        "Could not find an available name in {dir}: {name}" => {
            "无法在 {dir} 中找到可用名称：{name}"
        }
        "Could not inspect {path}: {source}" => "无法检查 {path}：{source}",
        "Could not move to trash: {error}" => "无法移到回收站：{error}",
        "Could not move {path}: {source}" => "无法移动 {path}：{source}",
        "Could not move: {error}" => "无法移动：{error}",
        "Could not open file: {error}" => "无法打开文件：{error}",
        "Could not open folder: {error}" => "无法打开文件夹：{error}",
        "Could not open link: {error}" => "无法打开链接：{error}",
        "Could not open the file manager: {error}" => "无法打开文件管理器：{error}",
        "Could not open {path}: {error}" => "无法打开 {path}：{error}",
        "Could not read an entry in the folder ({path}): {source}" => {
            "无法读取文件夹中的一项（{path}）：{source}"
        }
        "Could not read child nodes: {error}" => "无法读取子节点：{error}",
        "Could not read clipboard files: {error}" => "无法读取剪贴板文件：{error}",
        "Could not read clipboard image: {error}" => "无法读取剪贴板图片：{error}",
        "Could not write clipboard files: {error}" => "无法写入剪贴板文件：{error}",
        "Could not read directory {path}: {source}" => "无法读取目录 {path}：{source}",
        "Could not read file type {path}: {source}" => "无法读取文件类型 {path}：{source}",
        "Could not read folder {path}: {source}" => "无法读取文件夹 {path}：{source}",
        "Could not write image to {path}: {source}" => "无法写入图片 {path}：{source}",
        "Could not read image file {path}: {source}" => "无法读取图片文件 {path}：{source}",
        "Could not read image file: {error}" => "无法读取图片文件：{error}",
        "Could not read link target {path}: {source}" => "无法读取链接目标 {path}：{source}",
        "Could not read or write settings: {error}" => "无法读取或写入设置：{error}",
        "Could not read the previous session; started with an empty document: {error}" => {
            "无法读取上次会话，已从空文档启动：{error}"
        }
        "Could not read the trash directory: {path}" => "无法读取回收站目录：{path}",
        "Could not recover draft: {error}" => "恢复草稿失败：{error}",
        "Could not refresh folder: {error}" => "无法刷新文件夹：{error}",
        "Could not refresh subfolder: {error}" => "无法刷新子文件夹：{error}",
        "Could not reload the file from disk: {error}" => "无法重新加载磁盘文件：{error}",
        "Could not rename {path}: {source}" => "无法重命名 {path}：{source}",
        "Could not restore session tab {index}: {path}" => {
            "无法恢复会话标签（第 {index} 个）：{path}"
        }
        "Could not restore the folder sidebar ({path}): {error}" => {
            "无法恢复文件夹侧边栏（{path}）：{error}"
        }
        "Could not scan recovery drafts: {error}" => "无法扫描恢复草稿：{error}",
        "Create" => "创建",
        "Create a folder for organizing notes" => "创建一个用于整理笔记的文件夹",
        "Create a Markdown child node for the current node" => "为当前节点创建一个 Markdown 子节点",
        "Create a Markdown node at the current node's level" => {
            "在当前节点所在层级创建一个 Markdown 节点"
        }
        "Create a new Markdown note" => "创建一个新的 Markdown 笔记",
        "Delete to Trash" => "删除到回收站",
        "Moved, but could not restore the parent note: {error}" => {
            "已移动，但无法还原父笔记：{error}"
        }
        "Disk file changed" => "磁盘文件已变化",
        "Draft recovered, but the original file on disk changed after the crash; saving will overwrite it. Please confirm first." => {
            "已恢复草稿，但磁盘上的原文件在崩溃后发生了变化；保存会覆盖该文件，请先确认。"
        }
        "Duplicate path in session skipped: {path}" => "会话中的重复路径已跳过：{path}",
        "Enter a title only; a .md child node will be created and existing files will not be overwritten." => {
            "只输入标题；将创建 .md 子节点，不会覆盖已有文件。"
        }
        "Enter a title only; a .md file will be created and existing files will not be overwritten." => {
            "只输入标题；将创建 .md 文件，不会覆盖已有文件。"
        }
        "Enter a title only; a .md sibling node will be created and existing files will not be overwritten." => {
            "只输入标题；将创建 .md 同级节点，不会覆盖已有文件。"
        }
        "Existing folders will not be overwritten; the name cannot contain path separators." => {
            "不会覆盖已有文件夹；名称不能包含路径分隔符。"
        }
        "File dialog failed: {error}" => "文件对话框失败：{error}",
        "File dialog is unavailable: {error}" => "文件对话框不可用：{error}",
        "File is not valid UTF-8: {path} (byte offset {offset}, error length {length})" => {
            "文件不是有效的 UTF-8：{path}（字节偏移 {offset}，错误长度 {length}）"
        }
        "File is read-only and cannot be saved: {path}" => "文件只读，无法保存：{path}",
        "File not found: {path}" => "找不到文件：{path}",
        "The file is binary or is not supported text: {path}" => {
            "该文件是二进制文件或不受支持的文本：{path}"
        }
        "Unsupported text encoding ({encoding}): {path}" => {
            "不支持的文本编码（{encoding}）：{path}"
        }
        "The file could not be decoded reliably as {encoding}: {path}" => {
            "无法按 {encoding} 可靠解码该文件：{path}"
        }
        "This file is not UTF-8 and is read-only; it cannot be saved: {path}" => {
            "该文件不是 UTF-8，处于只读状态，无法保存：{path}"
        }
        "Some bytes could not be decoded with this file's encoding and were replaced with U+FFFD; the file is read-only." => {
            "部分字节无法按该编码解码，已用替代字符显示；文件为只读。"
        }
        "The original file is not UTF-8 and cannot be overwritten; the recovered draft was opened as an untitled document." => {
            "原始文件不是 UTF-8，不能被覆盖；恢复的草稿已作为未命名文档打开。"
        }
        "File or folder does not exist: {path}" => "文件或文件夹不存在：{path}",
        "File read/write failed: {path} ({source})" => "文件读写失败：{path}（{source}）",
        "Folder name" => "文件夹名",
        "Folder {path} has more than {max} visible entries; the list was truncated." => {
            "文件夹 {path} 超过 {max} 个可显示项，已截断显示。"
        }
        "Font size must be a number in {min}–{max}" => "字号必须是 {min}–{max} 的数字",
        "Font size must be between {min} and {max}" => "字号必须在 {min}–{max} 之间",
        "Front Matter · {lines} lines" => "Front Matter · {lines} 行",
        "Image data exceeds the 16 MB limit: {name}" => "图片数据超过 16 MB 上限：{name}",
        "Image exceeds the 32 MP pixel limit" => "图片超过 32 MP 像素上限",
        "Image file does not exist" => "图片文件不存在",
        "Image file does not exist: {path}" => "图片文件不存在：{path}",
        "Image file exceeds the 16 MB limit" => "图片文件超过 16 MB 上限",
        "Image file exceeds the 16 MB limit: {path}" => "图片文件超过 16 MB 上限：{path}",
        "Image file name contains control characters: {path}" => "图片文件名包含控制字符：{path}",
        "Image file name is not valid UTF-8: {path}" => "图片文件名不是合法 UTF-8：{path}",
        "Images cannot be inserted into table cells" => "表格单元格内不能插入图片",
        "Insert image" => "插入图片",
        "Invalid image file name: {name}" => "无效的图片文件名：{name}",
        "Image tabs are read-only and cannot be saved: {path}" => {
            "图片页签为只读，不能保存：{path}"
        }
        "Image path is empty" => "图片路径为空",
        "Image path is not a file" => "图片路径不是文件",
        "Image pixel dimensions are too large; display was skipped" => {
            "图片像素尺寸过大，已跳过显示"
        }
        "Invalid path: {path}" => "路径无效：{path}",
        "Invalid link anchor: {anchor}" => "链接锚点无效：{anchor}",
        "Keep local changes" => "保留本地修改",
        "The document has no heading anchor: {anchor}" => "文档中找不到标题锚点：{anchor}",
        "Link protocol is not allowed" => "链接协议不在允许列表中",
        "Link target does not exist: {path}" => "链接目标不存在：{path}",
        "Link target is not a file: {path}" => "链接目标不是文件：{path}",
        "Link text" => "链接文字",
        "Ln {line}, Col {column}" => "第 {line} 行，第 {column} 列",
        "Modified" => "已修改",
        "Move file" => "移动文件",
        "Move folder" => "移动文件夹",
        "Move folder “{name}” and its contents to the trash?" => {
            "将文件夹“{name}”及其中的内容移到回收站？"
        }
        "Move “{name}” to the trash?" => "将“{name}”移到回收站？",
        "Move “{source}” to “{target}”?" => "将“{source}”移动到“{target}”吗？",
        "Name cannot be empty" => "名称不能为空",
        "Name cannot be “.” or “..”" => "名称不能是 “.” 或 “..”",
        "Name is too long (maximum {max} characters)" => "名称过长（最多 {max} 个字符）",
        "Name is unchanged" => "名称未改变",
        "Name “{name}” cannot end with a dot" => "名称“{name}”不能以点结尾",
        "Name “{name}” contains invalid characters" => "名称“{name}”包含非法字符",
        "Name “{name}” is a reserved system name" => "名称“{name}”是系统保留名称",
        "New" => "新建",
        "New child node" => "新建子节点",
        "New file" => "新建文件",
        "New folder" => "新建文件夹",
        "New name" => "新名称",
        "New sibling node" => "新建同级节点",
        "No command-line files are available; started with an empty document." => {
            "命令行文件都不可用，已从空文档启动。"
        }
        "No file tree is open." => "当前没有打开的文件结构。",
        "No image file in the clipboard" => "剪贴板中没有图片文件",
        "No files in the clipboard" => "剪贴板中没有文件",
        "No tabs from the previous session are available; started with an empty document." => {
            "上次会话的标签都不可用，已从空文档启动。"
        }
        "Node title" => "节点标题",
        "Not a regular file: {path}" => "不是普通文件：{path}",
        "Only existing files or document folders can be opened from links" => {
            "链接只能打开已存在的文件或文档文件夹"
        }
        "Only Markdown notes can have child nodes: {path}" => {
            "只有 Markdown 笔记可以创建子节点：{path}"
        }
        "Only the name changes; content, location, and open tabs stay the same." => {
            "只修改名称；内容、位置和已打开的标签保持不变。"
        }
        "Only the node title changes; the {suffix} extension stays the same." => {
            "只修改节点标题；扩展名 {suffix} 保持不变。"
        }
        "Open" => "打开",
        "Open file" => "打开文件",
        "Open folder" => "打开文件夹",
        "Open Markdown file" => "打开 Markdown 文件",
        "Operation cancelled" => "操作已取消",
        "Overwrite" => "覆盖保存",
        "Parent is missing or is not a directory: {path}" => "父目录不存在或不是文件夹：{path}",
        "Pasted {count} images; ignored {ignored} non-image files" => {
            "已粘贴 {count} 张图片，已忽略 {ignored} 个非图片文件"
        }
        "Pasting images into table cells is not supported" => "表格单元格内不支持粘贴图片",
        "Path is not a directory: {path}" => "该路径不是文件夹：{path}",
        "Permission denied: {path}" => "没有访问权限：{path}",
        "Quit" => "退出",
        "Read-only" => "只读",
        "Recent folder does not exist: {path}" => "最近文件夹不存在：{path}",
        "Reload" => "重新加载",
        "Remote, data:, and file: images are not supported" => {
            "不支持远程地址、data: 或 file: 图片"
        }
        "Removed {count} missing paths from recent folders." => {
            "已从最近文件夹移除 {count} 个不存在的路径。"
        }
        "Rename" => "重命名",
        "Rename “{title}”" => "给“{title}”起一个新名称",
        "Save As…" => "另存为…",
        "Save Markdown file" => "保存 Markdown 文件",
        "Save the document before pasting an image" => "请先保存文档，再粘贴图片",
        "Saved" => "已保存",
        "Sel {count}" => "选中 {count}",
        "Session version {version} is newer than this app; defaults are in use." => {
            "会话文件版本 {version} 高于当前应用版本，已使用默认设置。"
        }
        "Settings field editor.font_family is invalid; restored default {default}" => {
            "设置项 editor.font_family 无效，已恢复默认值 {default}"
        }
        "Settings field editor.font_size is outside {min}–{max}; restored default {default}" => {
            "设置项 editor.font_size 超出 {min}–{max}，已恢复默认值 {default}"
        }
        "Settings field language is not recognized ({value}); restored default system" => {
            "设置项 language 无法识别（{value}），已恢复默认值 system"
        }
        "Settings field recent.max is outside 1–{max}; restored default {default}" => {
            "设置项 recent.max 超出 1–{max}，已恢复默认值 {default}"
        }
        "Settings field recovery.interval_secs is outside {min}–{max}; restored default {default}" => {
            "设置项 recovery.interval_secs 超出 {min}–{max}，已恢复默认值 {default}"
        }
        "Settings field theme is not recognized ({value}); restored default system" => {
            "设置项 theme 无法识别（{value}），已恢复默认值 system"
        }
        "Settings field workspace.folder_display is not recognized ({value}); restored default document" => {
            "设置项 workspace.folder_display 无法识别（{value}），已恢复默认值 document"
        }
        "Settings version {version} is newer than this app; defaults are in use." => {
            "设置文件版本 {version} 高于当前应用版本，已使用默认设置。"
        }
        "System file operation failed (error code {code})" => "系统文件操作失败（错误码 {code}）",
        "Table header/separator rows cannot be deleted; delete body rows or switch to Source." => {
            "表头行/分隔行不能删除；请删除表体行，或切换到源码模式。"
        }
        "Target already exists: {path}" => "目标已存在：{path}",
        "Target does not exist: {path}" => "目标不存在：{path}",
        "The current font is not monospaced; Source/Wysiwyg caret and selection geometry may drift. Use Cascadia Mono or Consolas." => {
            "当前字体不是等宽字体，源码/渲染的光标/选区可能错位；建议改用 Cascadia Mono 或 Consolas。"
        }
        "The current tab has no visible node in the file tree and cannot be revealed." => {
            "当前标签在文件结构中没有可见节点，无法定位。"
        }
        "The current tab is not saved, so there is no folder to collapse." => {
            "当前标签尚未保存，文件结构中没有可折叠的目录。"
        }
        "The current tab is not saved, so there is no node to reveal." => {
            "当前标签尚未保存，文件结构中没有可定位的节点。"
        }
        "The current tab is outside the open file tree and cannot be revealed." => {
            "当前标签不在已打开的文件结构中，无法定位。"
        }
        "The current tab is outside the open file tree and cannot collapse folders." => {
            "当前标签不在已打开的文件结构中，无法折叠目录。"
        }
        "The document has no path yet; use Save As." => "当前文档还没有保存路径，请使用“另存为”。",
        "The document has not been saved; cannot resolve a relative image path" => {
            "文档尚未保存，无法解析相对图片路径"
        }
        "The document has not been saved; save it before opening a relative link" => {
            "文档尚未保存，请先保存再打开相对链接"
        }
        "The file changed on disk" => "文件已在磁盘上修改",
        "The file changed while switching the display encoding; try again." => {
            "切换显示编码期间文件发生变化，请重试。"
        }
        "The file changed on disk; save cancelled: {path}" => {
            "磁盘文件已被外部修改，保存已取消：{path}"
        }
        "The file was deleted from disk: {path}" => "磁盘文件已被删除：{path}",
        "The file was deleted from disk: {path}. The current content remains in the tab; saving will recreate the file." => {
            "磁盘文件已被删除：{path}。当前内容仍保留在标签中，保存将重新创建该文件。"
        }
        "The file was moved to the trash, but {count} tabs still have unsaved changes." => {
            "文件已移到回收站，但 {count} 个标签仍有未保存修改。"
        }
        "The recovery file is invalid." => "恢复文件格式无效。",
        "The session file is invalid; defaults are in use." => "会话文件格式无效，已使用默认设置。",
        "The settings file is invalid; defaults are in use." => {
            "设置文件格式无效，已使用默认设置。"
        }
        "The target folder note is already open in a tab; close it before creating a child node." => {
            "目标文件夹笔记已在标签中打开，请先关闭它再创建子节点。"
        }
        "This block is read-only; switch to Source to edit front matter or tables." => {
            "该块为只读占位；请切换到源码模式编辑 front matter 或表格。"
        }
        "This is a directory and cannot be opened as a document: {path}" => {
            "这是一个目录，无法作为文档打开：{path}"
        }
        "This path is already open in another tab: {path}" => "该路径已在另一个标签中打开：{path}",
        "This platform does not support revealing files in the file manager" => {
            "当前平台不支持文件管理器定位"
        }
        "This platform does not support the file manager" => "当前平台不支持文件管理器",
        "This platform does not support trash deletion" => "当前平台不支持回收站删除",
        "UNC, device, and invalid image paths are not supported" => {
            "不支持 UNC、设备或无效的图片路径"
        }
        "UNC, device, and invalid link paths are not supported" => {
            "不支持 UNC、设备或无效的链接路径"
        }
        "unknown" => "未知",
        "Unsupported image format: {path}" => "不支持的图片格式：{path}",
        "Symbolic links are not supported: {path}" => "不支持符号链接：{path}",
        "This entry type is not supported: {path}" => "不支持此条目类型：{path}",
        "Untitled" => "未命名",
        "Working folder root" => "工作区根目录",
        "{count} chars" => "{count} 字符",
        "{count} open files have unsaved changes; save or close them first." => {
            "{count} 个已打开文件有未保存修改，请先保存或关闭。"
        }
        "{message} It can be restored from the system trash." => "{message} 可以从系统回收站恢复。",
        "{words} words · about {minutes} min" => "{words} 词 · 约 {minutes} 分钟",
        "“{name}” is reserved for a folder note and cannot be used for another file or folder" => {
            "“{name}”是文件夹笔记的保留名称，不能用于其他文件或文件夹"
        }
        "“{title}” was changed by another program." => "“{title}” 已被其他程序修改。",
        "“{title}” was changed by another program. Reloading will discard unsaved changes." => {
            "“{title}” 已被其他程序修改。重新加载会丢弃当前未保存的修改。"
        }
        "“{title}” was changed on disk by another program. Saving before closing will overwrite those changes." => {
            "“{title}” 已在磁盘上被其他程序修改。关闭前保存会覆盖这些外部修改。"
        }
        "“{title}” was changed on disk by another program. Saving will overwrite those changes." => {
            "“{title}” 已在磁盘上被其他程序修改。保存会覆盖这些外部修改。"
        }
        _ => source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_parsing_and_resolution_are_stable() {
        assert_eq!(Language::parse("system"), Some(Language::System));
        assert_eq!(Language::parse("zh-CN"), Some(Language::ZhCn));
        assert_eq!(Language::parse("en_US"), Some(Language::En));
        assert_eq!(Language::parse("fr"), None);
        assert_eq!(Language::ZhCn.resolve(), ResolvedLanguage::ZhCn);
        assert_eq!(Language::En.resolve(), ResolvedLanguage::En);
    }

    #[test]
    fn translations_and_placeholders_switch_with_the_language() {
        assert_eq!(translate(ResolvedLanguage::ZhCn, "Saved"), "已保存");
        assert_eq!(
            format_message(
                ResolvedLanguage::ZhCn,
                "Could not open {path}: {error}",
                &[("path", "a.md".to_owned()), ("error", "denied".to_owned()),],
            ),
            "无法打开 a.md：denied"
        );
        assert_eq!(translate(ResolvedLanguage::En, "Saved"), "Saved");
        assert_eq!(
            format_message(
                ResolvedLanguage::En,
                "Could not open {path}: {error}",
                &[("path", "a.md".to_owned()), ("error", "denied".to_owned()),],
            ),
            "Could not open a.md: denied"
        );
        assert_eq!(
            format_message(
                ResolvedLanguage::En,
                "Could not open {path}: {error}",
                &[
                    ("path", "a{error}.md".to_owned()),
                    ("error", "denied".to_owned()),
                ],
            ),
            "Could not open a{error}.md: denied"
        );
    }
}
