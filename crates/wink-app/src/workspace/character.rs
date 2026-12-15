//! 人物：左侧的人物列表与主区的人物档案、关系。

use cpui::{IconName, Ui};

use wink_core::model::EntityKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section, entity_card};

/// 人物列表。
pub(super) fn character_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if button(
        ui,
        "character-create",
        ButtonSpec::new("新建人物")
            .look(ButtonLook::Outline)
            .icon(IconName::UserPlus)
            .fill_width(),
    ) {
        match workspace.db.create_character("新人物") {
            Ok(character) => {
                workspace.reload();
                workspace.character = Some(character.id);
            }
            Err(error) => workspace.save_error = Some(format!("新建人物失败：{error}")),
        }
    }
    if workspace.characters.is_empty() {
        ui.text("还没有人物。").muted().text_sm().mx(4);
        return;
    }
    let mut selected = workspace.character;
    let mut removed = None;
    for character in &workspace.characters {
        ui.key(character.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.character;
                if ui
                    .sidebar_item(&mut pick, Some(character.id), &character.character_name)
                    .icon(IconName::User)
                    .clicked()
                {
                    selected = Some(character.id);
                }
                if button(
                    ui,
                    "character-delete",
                    ButtonSpec::new("删除人物")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除人物"),
                ) {
                    removed = Some(character.id);
                }
            });
        });
    }
    if let Some(id) = removed {
        workspace.pending_delete = Some(crate::DeleteAction::Character(id));
    }
    workspace.character = selected;
}

/// 人物档案与关系详情。
pub(super) fn character_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .character
        .and_then(|id| workspace.characters.iter().position(|c| c.id == id))
    else {
        ui_kit::empty_state(
            ui,
            IconName::User,
            "没有选中人物",
            "在左侧选一个人物，或者新建一个。",
            |_| {},
        );
        return;
    };
    let mut character = workspace.characters[index].clone();
    let mut changed = false;
    let mut aliases = character.character_aliases.join(", ");
    let relations = workspace
        .db
        .relations_of(wink_core::model::EntityRef::new(EntityKind::Character, character.id))
        .unwrap_or_default();
    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::User,
            &character.character_name,
            &format!(
                "{} · {} · {} 条关系",
                if character.character_role.is_empty() {
                    "未定位"
                } else {
                    &character.character_role
                },
                if character.character_identity.is_empty() {
                    "身份待补"
                } else {
                    &character.character_identity
                },
                relations.len()
            ),
            |_| {},
        );
        detail_section(ui, "基础档案", "身份、定位与动机", |ui| {
            ui.form().children(|ui| {
                macro_rules! text_field {
                    ($label:expr, $field:ident, $rows:expr) => {
                        ui.field($label).children(|ui| {
                            let input = if $rows > 1 {
                                ui.textarea(&mut character.$field)
                                    .max_rows($rows)
                                    .response()
                            } else {
                                ui.text_input(&mut character.$field).response()
                            };
                            changed |= input.changed();
                        })
                    };
                }
                text_field!("姓名", character_name, 1);
                text_field!("定位", character_role, 1);
                text_field!("身份", character_identity, 1);
                text_field!("年龄", character_age, 1);
                text_field!("动机", character_motive, 2);
                text_field!("弧光", character_arc, 3);
                ui.field("别名（逗号分隔）")
                    .children(|ui| changed |= ui.text_input(&mut aliases).response().changed());
            });
        });
        detail_section(ui, "形象与性格", "外貌、说话方式与生平", |ui| {
            ui.form().children(|ui| {
                macro_rules! text_field {
                    ($label:expr, $field:ident, $rows:expr) => {
                        ui.field($label).children(|ui| {
                            let input = if $rows > 1 {
                                ui.textarea(&mut character.$field)
                                    .max_rows($rows)
                                    .response()
                            } else {
                                ui.text_input(&mut character.$field).response()
                            };
                            changed |= input.changed();
                        })
                    };
                }
                text_field!("外貌", character_appearance, 3);
                text_field!("说话方式", character_speech, 2);
                text_field!("性格", character_personality, 2);
                text_field!("生平", character_biography, 6);
            });
        });
        detail_section(
            ui,
            "故事状态",
            "当前位置、伤势、持有物与知情边界",
            |ui| {
                ui.form().children(|ui| {
                    macro_rules! text_field {
                        ($label:expr, $field:ident, $rows:expr) => {
                            ui.field($label).children(|ui| {
                                let input = if $rows > 1 {
                                    ui.textarea(&mut character.$field)
                                        .max_rows($rows)
                                        .response()
                                } else {
                                    ui.text_input(&mut character.$field).response()
                                };
                                changed |= input.changed();
                            })
                        };
                    }
                    text_field!("当前所在", current_location, 1);
                    text_field!("伤势", current_injuries, 1);
                    text_field!("持有物", current_possessions, 1);
                    text_field!("能力", current_abilities, 2);
                    text_field!("情绪", current_emotion, 1);
                    text_field!("当前目标", current_goal, 1);
                    text_field!("知情边界", knowledge_boundary, 3);
                });
            },
        );
        detail_section(ui, "关系", "AI 写作时会自动发现并登记", |ui| {
            if relations.is_empty() {
                ui.text("还没有关系。AI 写作时会自动发现并登记。").muted().text_sm();
            }
            for relation in relations {
                let other = if relation.source_ref.entity_kind == EntityKind::Character
                    && relation.source_ref.entity_id == character.id
                {
                    relation.target_ref
                } else {
                    relation.source_ref
                };
                let name = workspace
                    .db
                    .entity_name(other)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| format!("{} {}", other.entity_kind.key(), other.entity_id));
                entity_card(
                    ui,
                    &format!("{} · {}", relation.relation_name, name),
                    &relation.relation_proof,
                    None,
                    |_| {},
                );
            }
        });
    });
    if changed {
        character.character_aliases = wink_core::split_list(&aliases);
        let _ = workspace.db.update_character(&character);
        workspace.reload();
    }
}
