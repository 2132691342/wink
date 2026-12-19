//! 不开窗口把界面渲染成 PNG：`wink --shot <目录>`。
//!
//! 用 CPUI 的离屏绘制目标（[`cpui::Offscreen`]）画出各主要界面并存成图片，用来在没有显示器的环境里检查界面。

use std::path::{Path, PathBuf};

use cpui::{Context, Offscreen, Theme};

use wink_core::ai::{ModelCaps, Protocol, Slot};
use wink_core::model::{ChapterKind, ChapterStatus, WorkStatus};

use crate::{Wink, settings, workspace};

/// 一张截图：名称、宽度、高度。
struct Shot {
    shot_name: &'static str,
    width: f32,
    height: f32,
    setup: fn(&mut Wink),
}

/// 各主要界面的截图清单。
fn shots() -> Vec<Shot> {
    vec![
        Shot {
            shot_name: "01-onboarding",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.onboarding_open = true;
                app.onboarding_step = crate::onboarding::Step::Provider;
            },
        },
        Shot {
            shot_name: "02-library",
            width: 1280.0,
            height: 800.0,
            setup: |_| {},
        },
        Shot {
            shot_name: "03-workspace-editor",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.show_meta = true;
                    // 打开最近一个会话，面板头部才会出现「新会话 / 历史」。
                    if let Some(session) = workspace.sessions().first() {
                        workspace.open_session(Some(session.id));
                    }
                }
            },
        },
        Shot {
            shot_name: "04-workspace-outline",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.nav = workspace::Nav::Outline;
                }
            },
        },
        Shot {
            shot_name: "05-workspace-characters",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.nav = workspace::Nav::Characters;
                    workspace.character = workspace.characters.first().map(|c| c.id);
                }
            },
        },
        Shot {
            shot_name: "06-workspace-skills",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.nav = workspace::Nav::Skills;
                    workspace.skill = workspace.skills.first().map(|s| s.id);
                }
            },
        },
        Shot {
            shot_name: "13-workspace-workflow",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.nav = workspace::Nav::Workflow;
                    if workspace.workflows.is_empty() {
                        workspace.create_workflow("整本书流水线");
                    } else {
                        workspace.open_workflow(workspace.workflows.first().map(|workflow| workflow.id));
                    }
                }
            },
        },
        Shot {
            shot_name: "07-workspace-todo",
            width: 1440.0,
            height: 900.0,
            setup: |app| {
                let _ = app.open_work(1);
                if let Some(workspace) = &mut app.workspace {
                    workspace.nav = workspace::Nav::Todo;
                }
            },
        },
        Shot {
            shot_name: "12-confirm-delete",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.confirm_delete = Some(crate::DeleteRequest::for_action(crate::DeleteAction::Work(1), None));
            },
        },
        Shot {
            shot_name: "08-settings-providers",
            width: 1280.0,
            height: 800.0,
            setup: |app| app.show_settings = true,
        },
        Shot {
            shot_name: "09-settings-slots",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Slots;
            },
        },
        Shot {
            shot_name: "10-settings-agents",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Agents;
            },
        },
        Shot {
            shot_name: "11-settings-usage",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Usage;
            },
        },
        Shot {
            shot_name: "14-settings-skills",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                let _ = app.open_work(1);
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Skills;
            },
        },
        Shot {
            shot_name: "15-settings-permissions",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                let _ = app.store.set_tool_permission(&wink_core::ai::ToolPermission {
                    tool_name: "chapter_update".to_owned(),
                    tool_action: "*".to_owned(),
                    permission_decision: wink_core::ai::Permission::Allow,
                    permission_scope: wink_core::ai::PermissionScope::Work,
                    permission_scope_id: Some(1),
                });
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Permissions;
            },
        },
        Shot {
            shot_name: "16-settings-appearance",
            width: 1280.0,
            height: 800.0,
            setup: |app| {
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Appearance;
            },
        },
    ]
}

/// 把各界面渲染到 `out` 目录。`dark` 为真时用深色主题。
/// # Errors
/// 临时存储无法创建，或图片无法写入。
pub fn capture(out: &Path, dark: bool) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out).map_err(|error| format!("{}：{error}", out.display()))?;
    let root = std::env::temp_dir().join(format!("wink-shots-{}", wink_core::now_ms()));
    let mut app = Wink::open(root.clone()).map_err(|error| error.to_string())?;
    seed(&mut app)?;
    let (light, night) = Wink::themes();
    // 离屏渲染是紧循环，帧与帧之间几乎不耗时，过渡动画永远停在起点：
    // 对话框只剩半透明残影。截图要的是终态，所以关掉过渡。
    let theme = Theme {
        motion: 0.0,
        ..if dark { night } else { light }
    };
    let mut written = Vec::new();
    for shot in shots() {
        app.confirm_delete = None;
        app.show_settings = false;
        app.workspace = None;
        app.onboarding_open = false;
        (shot.setup)(&mut app);
        // 引导只该出现在它自己的那张图里：拍完就关掉。
        app.onboarding_open = shot.shot_name == "01-onboarding";
        if shot.shot_name == "01-onboarding" {
            app.onboarding_step = crate::onboarding::Step::Provider;
        }
        if app.show_settings {
            app.settings.reload(&app.store);
        }
        let mut target = Offscreen::new(shot.width, shot.height, 1.0).map_err(|error| error.to_string())?;
        let mut context = Context::new(theme);
        for _ in 0..3 {
            context.frame(&mut target, &mut app);
        }
        let snapshot = target.snapshot();
        let rgba = unpack(&snapshot.pixels);
        let png = cpui_render::png::encode(snapshot.width, snapshot.height, &rgba);
        let path = out.join(format!("{}{}.png", shot.shot_name, if dark { "-dark" } else { "" }));
        std::fs::write(&path, png).map_err(|error| format!("{}：{error}", path.display()))?;
        written.push(path);
    }
    drop(app);
    let _ = std::fs::remove_dir_all(&root);
    Ok(written)
}

/// `wink --shot <目录> [--dark]`。
pub fn run(args: &[String]) -> std::process::ExitCode {
    let Some(out) = args.first() else {
        eprintln!("用法：wink --shot <目录> [--dark]");
        return std::process::ExitCode::from(2);
    };
    let dark = args.iter().any(|arg| arg == "--dark");
    match capture(Path::new(out), dark) {
        Ok(paths) => {
            for path in paths {
                println!("{}", path.display());
            }
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("wink: 截图失败：{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// 把 `0xAARRGGBB` 的像素拆成 RGBA 字节。
fn unpack(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for &pixel in pixels {
        out.push(((pixel >> 16) & 0xff) as u8);
        out.push(((pixel >> 8) & 0xff) as u8);
        out.push((pixel & 0xff) as u8);
        out.push(((pixel >> 24) & 0xff) as u8);
    }
    out
}

/// 往临时库里写一部演示作品、几个人物、一些设定与一个供应商。
fn seed(app: &mut Wink) -> Result<(), String> {
    let map = |error: wink_store::Error| error.to_string();
    let mut work = app.store.create_work("剑与回响", "演示").map_err(map)?;
    work.work_status = WorkStatus::Active;
    work.work_category = "玄幻".to_owned();
    work.work_tags = vec!["群像".to_owned(), "热血".to_owned(), "慢热".to_owned()];
    work.work_synopsis = "少年林渊背着断剑下山，在临渊城里卷入了城主府与赵家的旧怨。".to_owned();
    app.store.update_work(&work).map_err(map)?;
    let collection = app.store.create_collection("连载中").map_err(map)?;
    app.store.add_to_collection(collection.id, work.id).map_err(map)?;
    let second = app.store.create_work("雨夜追车", "演示").map_err(map)?;
    let mut second = second;
    second.work_status = WorkStatus::Completed;
    app.store.update_work(&second).map_err(map)?;
    let third = app.store.create_work("旧城档案", "演示").map_err(map)?;
    let _ = third;

    let db = app.store.open_work(work.id).map_err(map)?;
    wink_agent::builtin::install_skills(&db).map_err(|error| error.to_string())?;
    let volume = db
        .create_chapter(None, ChapterKind::Volume, "第一卷 少年游", None)
        .map_err(map)?;
    let chapters = [
        ("第一章 下山", "林渊背着断剑离开青石镇。", ChapterStatus::Done, 4),
        (
            "第二章 夜雨",
            "临渊城连下三天雨，城主府的告示贴满了长街。",
            ChapterStatus::Done,
            6,
        ),
        (
            "第三章 断剑",
            "断剑在赵无极面前第一次发出嗡鸣。",
            ChapterStatus::Draft,
            8,
        ),
        ("第四章 旧约", "", ChapterStatus::Outline, 2),
    ];
    for (index, (title, body, status, tension)) in chapters.iter().enumerate() {
        let mut chapter = db
            .create_chapter(Some(volume.id), ChapterKind::Chapter, title, None)
            .map_err(map)?;
        chapter.chapter_content = body.repeat(12);
        chapter.chapter_outline = format!("{title}：主角要解决的核心问题。");
        chapter.chapter_status = *status;
        chapter.chapter_tension = *tension;
        chapter.chapter_emotion = ["平静", "压抑", "紧张", "期待"][index].to_owned();
        db.update_chapter(&chapter).map_err(map)?;
    }
    db.create_rule("不写破折号", "正文中不使用「——」，改用逗号或句号。")
        .map_err(map)?;
    db.create_rule("对话即交锋", "每句台词都要有目的，不写寒暄。")
        .map_err(map)?;
    db.save_outline(&wink_core::model::Outline {
        outline_premise: "断剑里封着上一代城主的剑意。".to_owned(),
        outline_goal: "林渊要查清父亲失踪的真相。".to_owned(),
        outline_conflict: "城主府与赵家都在找断剑。".to_owned(),
        outline_stakes: "断剑被夺，林渊会失去唯一的线索。".to_owned(),
        outline_payoff: "断剑在林渊手里重铸。".to_owned(),
        remark: String::new(),
        ..wink_core::model::Outline::default()
    })
    .map_err(map)?;
    for (timepoint, goal) in [
        ("第 1 年冬", "林渊下山"),
        ("第 2 年春", "卷入临渊城旧怨"),
        ("第 2 年夏", "断剑被夺"),
    ] {
        db.create_beat(timepoint, goal).map_err(map)?;
    }
    let hero = db.create_character("林渊").map_err(map)?;
    let mut hero = hero;
    hero.character_role = "主角".to_owned();
    hero.character_identity = "青石镇少年，铁匠之子".to_owned();
    hero.character_motive = "查明父亲失踪的真相".to_owned();
    hero.character_arc = "从只想自保，到愿意为同伴承担代价".to_owned();
    hero.character_speech = "话少，句子短，紧张时会摸剑柄".to_owned();
    hero.character_personality = "倔强，认死理".to_owned();
    hero.current_location = "临渊城".to_owned();
    hero.knowledge_boundary = "知道父亲留下了一封信，不知道信的内容".to_owned();
    hero.character_aliases = vec!["渊哥".to_owned()];
    db.update_character(&hero).map_err(map)?;
    let rival = db.create_character("赵无极").map_err(map)?;
    let mut rival = rival;
    rival.character_role = "对手".to_owned();
    rival.character_identity = "赵家家主".to_owned();
    rival.character_motive = "夺回断剑，重振赵家".to_owned();
    db.update_character(&rival).map_err(map)?;
    db.create_relation(
        wink_core::model::EntityRef::new(wink_core::model::EntityKind::Character, hero.id),
        wink_core::model::EntityRef::new(wink_core::model::EntityKind::Character, rival.id),
        "敌对",
    )
    .map_err(map)?;
    let sword = db
        .create_entity(wink_core::model::EntityKind::Item, "断剑")
        .map_err(map)?;
    let mut sword = sword;
    sword.entity_summary = "林家世代相传的断剑".to_owned();
    sword.entity_detail = "剑身只剩半截，靠近特定的人时会发出嗡鸣。".to_owned();
    sword.entity_tags = vec!["武器".to_owned(), "遗物".to_owned()];
    db.update_entity(&sword).map_err(map)?;
    db.create_entity(wink_core::model::EntityKind::Location, "临渊城")
        .map_err(map)?;
    db.create_entity(wink_core::model::EntityKind::Faction, "城主府")
        .map_err(map)?;
    let planted = db
        .create_foreshadowing("母亲留下的玉佩", "玉佩在夜里会发出微光")
        .map_err(map)?;
    let mut planted = planted;
    planted.foreshadow_status = wink_core::model::ForeshadowStatus::Planted;
    db.update_foreshadowing(&planted).map_err(map)?;
    db.create_foreshadowing("老仆的真实身份", "老仆在赵家的人面前没有下跪")
        .map_err(map)?;
    let mut document = db.create_document(None, false, "力量体系").map_err(map)?;
    document.document_content = "# 力量体系\n\n九品制，每三品一道关。".to_owned();
    db.update_document(&document).map_err(map)?;
    db.add_story_state(
        None,
        "林渊在临渊城外被赵家的人截住，负伤逃入乱葬岗。",
        &serde_json::json!({}),
    )
    .map_err(map)?;
    for (title, status) in [
        ("补完第三卷的大纲", wink_core::model::TaskStatus::Todo),
        ("把赵无极的动机写实", wink_core::model::TaskStatus::Doing),
        ("整理九品力量体系", wink_core::model::TaskStatus::Done),
    ] {
        let task = db
            .create_task(title, wink_core::model::TaskSource::Manual)
            .map_err(map)?;
        db.set_task_status(task.id, status).map_err(map)?;
    }
    app.store.refresh_word_count(work.id).map_err(map)?;

    // 两个会话：一个早先开的，一个正在聊，用来验证「历史会话」能回去。
    let demo_message = |session: i64, role: &str, text: &str| wink_core::ai::Message {
        id: 0,
        session_id: session,
        message_role: role.to_owned(),
        message_kind: wink_core::ai::MessageKind::Text,
        speaker_name: None,
        message_content: text.to_owned(),
        reasoning_content: None,
        message_tool_calls: "[]".to_owned(),
        tool_call_id: None,
        token_usage: None,
        model_id: None,
        created_at: 0,
    };
    let older = db
        .create_session("第三章的钩子够不够", wink_core::ai::SessionMode::Chat, None, None)
        .map_err(map)?;
    let _ = db.add_message(&demo_message(older.id, "user", "第三章的钩子够不够？"));
    let _ = db.add_message(&demo_message(
        older.id,
        "assistant",
        "钩子偏弱：赵无极出场时只说了话，没让他付出代价。",
    ));
    let current = db
        .create_session("接着往下写", wink_core::ai::SessionMode::Chat, None, None)
        .map_err(map)?;
    let _ = db.add_message(&demo_message(current.id, "user", "接着第一章往下写一段。"));

    let provider = app
        .store
        .create_provider(
            "DeepSeek",
            Protocol::OpenAi,
            "https://api.deepseek.com/v1",
            "sk-demo-key-0123456789",
        )
        .map_err(map)?;
    let chat = app
        .store
        .upsert_model(
            provider.id,
            "deepseek-chat",
            "DeepSeek Chat",
            ModelCaps {
                supports_tools: true,
                supports_streaming: true,
                supports_vision: false,
                supports_reasoning: false,
            },
        )
        .map_err(map)?;
    app.store
        .upsert_model(
            provider.id,
            "deepseek-reasoner",
            "DeepSeek Reasoner",
            ModelCaps {
                supports_tools: true,
                supports_streaming: true,
                supports_vision: false,
                supports_reasoning: true,
            },
        )
        .map_err(map)?;
    app.store.set_slot(Slot::Chat, Some(chat.id), true).map_err(map)?;
    app.store.set_slot(Slot::Review, Some(chat.id + 1), true).map_err(map)?;
    for (feature, input, output) in [
        (wink_core::ai::Feature::Chat, 128_400, 42_100),
        (wink_core::ai::Feature::Roleplay, 64_000, 18_500),
        (wink_core::ai::Feature::Assistant, 22_000, 9_400),
        (wink_core::ai::Feature::Dream, 8_000, 1_200),
    ] {
        app.store
            .record_usage(&wink_core::ai::UsageRecord {
                id: 0,
                work_id: Some(work.id),
                session_id: None,
                provider_id: provider.id,
                model_id: chat.id,
                usage_feature: feature,
                token_usage: wink_core::chat::Usage {
                    input_tokens: input,
                    output_tokens: output,
                    ..Default::default()
                },
                created_at: wink_core::now_ms(),
            })
            .map_err(map)?;
    }
    app.library.reload(&app.store);
    app.settings.reload(&app.store);
    crate::onboarding::finish(&app.store);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 离屏渲染：每个界面都能画成 PNG；像素按 BGRA 拆；两套主题用同一套靛蓝主色。
    ///
    /// 这是唯一能检查「界面真的画出来了」的办法：没有显示器时也能跑。
    #[test]
    fn every_screen_renders_to_a_png_with_the_indigo_palette() {
        // 像素从 BGRA 拆成 RGBA。
        let rgba = unpack(&[0xff11_2233, 0x0044_5566]);
        assert_eq!(rgba, [0x11, 0x22, 0x33, 0xff, 0x44, 0x55, 0x66, 0x00]);

        // 两套主题：主色、底色与前景色都要分得开。
        let (light, dark) = crate::Wink::themes();
        assert_eq!(light.accent, cpui::Color::hex(0x6366f1));
        assert_eq!(light.accent_hover, cpui::Color::hex(0x818cf8));
        assert_eq!(light.background, cpui::Color::hex(0xf8fafc));
        assert_eq!(light.foreground, cpui::Color::hex(0x1e293b));
        assert_eq!(dark.accent, cpui::Color::hex(0x818cf8));
        assert_eq!(dark.background, cpui::Color::hex(0x0f172a));
        assert_eq!(dark.foreground, cpui::Color::hex(0xf1f5f9));
        assert!(light.muted != dark.muted, "两种主题的次要底色不同");

        // 每个界面都画出一张像样的 PNG。
        let out = std::env::temp_dir().join(format!("wink-shots-test-{}", std::process::id()));
        let paths = capture(&out, false).unwrap();
        assert_eq!(paths.len(), shots().len());
        for path in &paths {
            let bytes = std::fs::read(path).unwrap();
            assert_eq!(
                &bytes[..8],
                [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
                "{}",
                path.display()
            );
            assert!(bytes.len() > 2_000, "{} 太小，像是没有画出内容", path.display());
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}
