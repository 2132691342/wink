//! 人物：左侧的人物列表与主区的人物档案、关系。

use cpui::{IconName, Ui};

use wink_core::model::EntityKind;

use crate::button::{ButtonLook, ButtonSpec, button};

use super::Workspace;

pub(super) fn character_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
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
    let mut selected = workspace.character;
    let mut removed = None;
    for character in &workspace.characters {
        ui.key(character.id, |ui| {
            ui.row()
                .w_fill()
                .gap(6)
                .items_center()
                .px(4)
                .py(3)
                .rounded_md()
                .hover(|s| s.bg(theme.surface))
                .children(|ui| {
                    let mut pick = Some(character.id);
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

pub(super) fn character_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .character
        .and_then(|id| workspace.characters.iter().position(|c| c.id == id))
    else {
        ui.empty("没有选中人物").description("在左侧选一个人物，或者新建一个。");
        return;
    };
    let mut character = workspace.characters[index].clone();
    let mut changed = false;
    let mut aliases = character.character_aliases.join(", ");
    ui.scroll().fill().p(20).gap(10).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.title(&character.character_name);
            ui.spacer();
            ui.badge(format!(
                "{} 条关系",
                workspace
                    .db
                    .relations_of(wink_core::model::EntityRef::new(EntityKind::Character, character.id))
                    .map(|r| r.len())
                    .unwrap_or(0)
            ));
        });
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
            text_field!("外貌", character_appearance, 3);
            text_field!("说话方式", character_speech, 2);
            text_field!("性格", character_personality, 2);
            text_field!("生平", character_biography, 6);
            text_field!("当前所在", current_location, 1);
            text_field!("伤势", current_injuries, 1);
            text_field!("持有物", current_possessions, 1);
            text_field!("能力", current_abilities, 2);
            text_field!("情绪", current_emotion, 1);
            text_field!("当前目标", current_goal, 1);
            text_field!("知情边界", knowledge_boundary, 3);
            ui.field("别名（逗号分隔）")
                .children(|ui| changed |= ui.text_input(&mut aliases).response().changed());
        });
        ui.heading("关系");
        let relations = workspace
            .db
            .relations_of(wink_core::model::EntityRef::new(EntityKind::Character, character.id))
            .unwrap_or_default();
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
            ui.card().gap(2).children(|ui| {
                ui.text(format!("{} · {}", relation.relation_name, name)).font_bold();
                if !relation.relation_proof.is_empty() {
                    ui.text(&relation.relation_proof).muted().text_sm();
                }
            });
        }
    });
    if changed {
        character.character_aliases = wink_core::split_list(&aliases);
        let _ = workspace.db.update_character(&character);
        workspace.reload();
    }
}
