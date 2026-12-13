//! 导出：把作品写成纯文本或 Markdown。
//!
//! 导出是用户拿走的最后一道产物，编号、范围与内容都要对。

mod support;

use support::TempWork;

use wink_core::model::{ChapterKind, Outline};
use wink_core::text::{HeadingAlign, NumberStyle};
use wink_store::work::{ExportFormat, ExportOptions};

/// 章节按卷章顺序编号写出，卷号重排、章号在卷内连续。
#[test]
fn exporting_writes_the_chapters_in_order_with_numbered_headings() {
    let db = TempWork::new("export");
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut first = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    first.chapter_content = "他背着断剑下山。".to_owned();
    first.chapter_outline = "主角离开青石镇。".to_owned();
    db.update_chapter(&first).unwrap();
    let mut second = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "夜雨", None)
        .unwrap();
    second.chapter_content = "雨下了三天。".to_owned();
    db.update_chapter(&second).unwrap();

    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 2);
    assert!(result.export_text.contains("第一卷 少年游"), "{}", result.export_text);
    assert!(result.export_text.contains("第一章 下山"), "{}", result.export_text);
    assert!(result.export_text.contains("第二章 夜雨"), "{}", result.export_text);
    assert!(result.export_text.contains("他背着断剑下山。"));
    // 默认不导出章纲。
    assert!(!result.export_text.contains("主角离开青石镇。"));
    assert!(result.export_text.find("第一章").unwrap() < result.export_text.find("第二章").unwrap());
}

/// 编号样式与标题对齐可以切换。
#[test]
fn exporting_can_use_arabic_numbers_and_markdown_headings() {
    let db = TempWork::new("export-md");
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut chapter = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();

    let options = ExportOptions {
        export_format: ExportFormat::Markdown,
        number_style: NumberStyle::Arabic,
        heading_align: HeadingAlign::Left,
        ..ExportOptions::default()
    };
    let result = db.export(&options).unwrap();
    assert!(result.export_text.contains("# 第1卷 少年游"), "{}", result.export_text);
    assert!(result.export_text.contains("## 第1章 下山"), "{}", result.export_text);
}

/// 导出范围可以带上章纲、设定文档与全书大纲。
#[test]
fn exporting_can_include_the_outline_and_the_documents() {
    let db = TempWork::new("export-full");
    let mut chapter = db.create_chapter(None, ChapterKind::Chapter, "下山", None).unwrap();
    chapter.chapter_outline = "主角离开青石镇。".to_owned();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();
    let mut document = db.create_document(None, false, "力量体系").unwrap();
    document.document_content = "九品制。".to_owned();
    db.update_document(&document).unwrap();
    db.save_outline(&Outline {
        outline_premise: "断剑里封着剑意。".to_owned(),
        ..Outline::default()
    })
    .unwrap();

    let options = ExportOptions {
        include_outline: true,
        include_documents: true,
        include_story_outline: true,
        ..ExportOptions::default()
    };
    let result = db.export(&options).unwrap();
    assert!(result.export_text.contains("【章纲】"), "{}", result.export_text);
    assert!(result.export_text.contains("主角离开青石镇。"));
    assert!(result.export_text.contains("九品制。"), "{}", result.export_text);
    assert!(result.export_text.contains("【核心前提】"), "{}", result.export_text);
    assert!(result.export_text.contains("断剑里封着剑意。"));
}

/// 删掉的章节不进导出。
#[test]
fn exporting_skips_deleted_chapters() {
    let db = TempWork::new("export-deleted");
    let mut chapter = db.create_chapter(None, ChapterKind::Chapter, "下山", None).unwrap();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();
    db.delete_chapter(chapter.id).unwrap();
    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 0);
    assert!(!result.export_text.contains("下山"));
}
