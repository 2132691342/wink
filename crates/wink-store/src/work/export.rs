//! 导出：把作品里的正文、章纲与设定文档整理成一份纯文本或 Markdown。
//!
//! 章节编号按卷章顺序重排；导出只读，不改动作品库。

use wink_core::model::ChapterKind;
use wink_core::text::{HeadingAlign, NumberStyle, chapter_heading};

use super::WorkDb;
use crate::Result;

/// 导出成纯文本还是 Markdown。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    /// 纯文本：给投稿与阅读器用。
    #[default]
    Text,
    /// Markdown：标题用 `#` 层级，正文原样。
    Markdown,
}

impl ExportFormat {
    /// 名称。
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Text => "纯文本",
            ExportFormat::Markdown => "Markdown",
        }
    }

    /// 文件扩展名。
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Text => "txt",
            ExportFormat::Markdown => "md",
        }
    }
}

/// 导出的选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    /// 格式。
    pub export_format: ExportFormat,
    /// 章节编号的写法。
    pub number_style: NumberStyle,
    /// 标题对齐方式（纯文本用）。
    pub heading_align: HeadingAlign,
    /// 是否导出正文。
    pub include_body: bool,
    /// 是否导出章纲。
    pub include_outline: bool,
    /// 是否导出设定与素材文档。
    pub include_documents: bool,
    /// 是否导出全书大纲。
    pub include_story_outline: bool,
}

impl Default for ExportOptions {
    fn default() -> ExportOptions {
        ExportOptions {
            export_format: ExportFormat::Text,
            number_style: NumberStyle::Chinese,
            heading_align: HeadingAlign::Center,
            include_body: true,
            include_outline: false,
            include_documents: false,
            include_story_outline: false,
        }
    }
}

impl ExportOptions {
    /// 只要正文。
    pub fn body_only() -> ExportOptions {
        ExportOptions::default()
    }
}

/// 导出结果：正文文本与统计。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportResult {
    /// 整理好的文本。
    pub export_text: String,
    /// 导出的章节数。
    pub chapter_count: usize,
    /// 导出的字数。
    pub word_count: usize,
}

impl WorkDb {
    /// 按 `options` 导出这部作品。
    /// # Errors
    /// 读取作品库失败。
    pub fn export(&self, options: &ExportOptions) -> Result<ExportResult> {
        let chapters = self.chapters()?;
        let mut out = String::new();
        let mut chapter_count = 0;
        // 卷、章、番外各自计数：第几卷、第几章、第几个番外。
        let mut volume_number = 0u64;
        let mut chapter_number = 0u64;
        let mut extra_number = 0u64;

        for chapter in &chapters {
            match chapter.chapter_kind {
                ChapterKind::Volume => {
                    volume_number += 1;
                    // 换卷时章号归零：新的一卷从头数。
                    chapter_number = 0;
                    extra_number = 0;
                }
                ChapterKind::Chapter => {
                    chapter_number += 1;
                }
                ChapterKind::Extra => {
                    extra_number += 1;
                }
            }
            let number = match chapter.chapter_kind {
                ChapterKind::Volume => volume_number,
                ChapterKind::Chapter => chapter_number,
                ChapterKind::Extra => extra_number,
            };
            let heading = chapter_heading(
                number,
                &chapter.chapter_title,
                options.number_style,
                chapter.chapter_kind.label(),
            );
            if chapter.chapter_kind == ChapterKind::Volume {
                out.push_str(&self.heading_line(options, &heading, 1));
                out.push('\n');
                if options.include_outline && !chapter.chapter_outline.trim().is_empty() {
                    out.push_str(chapter.chapter_outline.trim());
                    out.push_str("\n\n");
                }
                continue;
            }
            chapter_count += 1;
            out.push_str(&self.heading_line(options, &heading, 2));
            out.push('\n');
            if options.include_outline && !chapter.chapter_outline.trim().is_empty() {
                out.push_str("【章纲】\n");
                out.push_str(chapter.chapter_outline.trim());
                out.push_str("\n\n");
            }
            if options.include_body {
                let body = chapter.chapter_content.trim();
                if !body.is_empty() {
                    out.push_str(body);
                    out.push_str("\n\n");
                }
            }
        }

        if options.include_story_outline {
            out.push_str(&self.story_outline_text(options));
        }
        if options.include_documents {
            out.push_str(&self.documents_text(options));
        }

        let word_count = wink_core::text::stats(&out).words();
        Ok(ExportResult {
            export_text: out.trim_end().to_owned(),
            chapter_count,
            word_count,
        })
    }

    /// 一行标题：按格式与对齐方式排版。
    fn heading_line(&self, options: &ExportOptions, heading: &str, level: u8) -> String {
        match options.export_format {
            ExportFormat::Markdown => format!("{} {heading}\n", "#".repeat(level as usize)),
            ExportFormat::Text => match options.heading_align {
                HeadingAlign::Left => format!("{heading}\n"),
                HeadingAlign::Center => format!("　　{heading}\n"),
            },
        }
    }

    /// 全书大纲一段。
    fn story_outline_text(&self, options: &ExportOptions) -> String {
        let Ok(outline) = self.outline() else {
            return String::new();
        };
        let mut out = String::new();
        out.push_str(&self.heading_line(options, "全书大纲", 1));
        out.push('\n');
        for (label, value) in [
            ("核心前提", &outline.outline_premise),
            ("主线目标", &outline.outline_goal),
            ("核心冲突", &outline.outline_conflict),
            ("赌注", &outline.outline_stakes),
            ("结局兑现", &outline.outline_payoff),
            ("备注", &outline.remark),
        ] {
            if value.trim().is_empty() {
                continue;
            }
            out.push_str(&format!("【{label}】\n{}\n\n", value.trim()));
        }
        out
    }

    /// 设定与素材文档一段：按父子顺序列出，不是文件夹的才带正文。
    fn documents_text(&self, options: &ExportOptions) -> String {
        let Ok(documents) = self.documents() else {
            return String::new();
        };
        if documents.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        out.push_str(&self.heading_line(options, "设定与素材", 1));
        out.push('\n');
        for document in &documents {
            let indent = document_depth(&documents, document.parent_id);
            let title = format!("{}{}", "　".repeat(indent), document.document_title.trim());
            out.push_str(&self.heading_line(options, &title, 3));
            out.push('\n');
            if document.is_folder {
                continue;
            }
            let content = document.document_content.trim();
            if !content.is_empty() {
                out.push_str(content);
                out.push_str("\n\n");
            }
        }
        out
    }
}

/// 一个文档在树里的深度（顶层的文件夹深度为 0）。
fn document_depth(documents: &[wink_core::model::Document], parent_id: Option<wink_core::Id>) -> usize {
    let mut depth = 0;
    let mut current = parent_id;
    // 层级很深也不会死循环：走过的节点不再往下找。
    let mut seen: Vec<wink_core::Id> = Vec::new();
    while let Some(id) = current {
        if seen.contains(&id) {
            break;
        }
        seen.push(id);
        depth += 1;
        current = documents
            .iter()
            .find(|document| document.id == id)
            .and_then(|document| document.parent_id);
    }
    depth
}
