//! 内置内容：人格、提示片段与技能包。
//!
//! 内置内容是程序自带的底子，装进用户作品库之后用户就能改，所以安装规则要一致。

mod support;

use support::Fixture;

use wink_agent::builtin;
use wink_agent::builtin::{install_skills, skill_from, skills};
use wink_core::skill::{is_valid_call_name, parse};

/// 每个人格有自己的标识与提示词。
#[test]
fn personas_have_unique_slugs_and_non_empty_prompts() {
    let personas = builtin::personas();
    let mut slugs: Vec<&str> = personas.iter().map(|persona| persona.persona_slug).collect();
    slugs.sort_unstable();
    let unique = slugs.len();
    slugs.dedup();
    assert_eq!(slugs.len(), unique, "人格标识重复");
    for persona in personas {
        assert!(!persona.persona_name.is_empty());
        assert!(!persona.persona_description.is_empty());
        assert!(!persona.persona_prompt.is_empty());
    }
}

/// 共享提示片段按固定顺序：核心规则、正文质量基线、写作手艺。
#[test]
fn fragments_are_in_the_documented_order() {
    let fragments = builtin::fragments();
    assert_eq!(fragments.len(), 3);
    assert!(fragments[0].starts_with("# 核心规则"));
    assert!(fragments[1].starts_with("# 正文质量基线"));
    assert!(fragments[2].starts_with("# 写作手艺"));
    assert!(builtin::ARBITRATION.starts_with("# 事实仲裁"));
}

/// 安装内置人格：第二次不重复写。
#[test]
fn install_agents_runs_once() {
    let fixture = Fixture::new();
    let created = builtin::install_agents(&fixture.store).unwrap();
    assert_eq!(created, builtin::personas().len());
    assert_eq!(
        builtin::install_agents(&fixture.store).unwrap(),
        0,
        "第二次安装不该重复写"
    );
    let agents = fixture.store.agents(None).unwrap();
    assert_eq!(agents.len(), builtin::personas().len());
    assert!(agents.iter().all(|agent| agent.is_builtin));
}

/// 每个内置技能包都能解析，调用名合法。
#[test]
fn every_builtin_skill_parses_and_has_a_valid_call_name() {
    for def in skills() {
        let pack = parse(def.source).unwrap();
        assert!(!pack.skill_meta.skill_name.is_empty());
        let call_name = wink_core::skill::call_name(&pack.skill_meta.skill_name, pack.skill_meta.call_name.as_deref());
        assert!(is_valid_call_name(&call_name), "{call_name}");
        // 工具名要用调用名，所以不能有下划线以外的怪字符。
        assert!(!call_name.contains(' '), "{call_name}");
    }
}

/// 安装内置技能到作品库：不覆盖用户已经改过的版本。
#[test]
fn install_skills_fills_the_work_database_and_keeps_user_edits() {
    let fixture = Fixture::new();
    let created = install_skills(&fixture.db).unwrap();
    assert_eq!(created, skills().len());
    assert_eq!(fixture.db.skills().unwrap().len(), skills().len());

    // 用户改了其中一个的正文，再装一次不会覆盖。
    let mut installed = fixture.db.skills().unwrap().remove(0);
    installed.skill_body = "我自己写的".to_owned();
    // 覆盖安装：内置技能也能被改，改动保留下来。
    fixture.db.install_skill(&installed, true).unwrap();
    assert_eq!(install_skills(&fixture.db).unwrap(), 0);
    let back = fixture.db.skill(installed.id).unwrap().unwrap();
    assert_eq!(back.skill_body, "我自己写的");
}

/// 内置技能能解析成可安装的技能。
#[test]
fn a_builtin_skill_becomes_an_installable_skill() {
    let def = skills().first().unwrap();
    let skill = skill_from(def).unwrap();
    assert!(is_valid_call_name(&skill.call_name));
    assert!(skill.is_builtin);
    assert_eq!(skill.skill_references.len(), def.references.len());
}
