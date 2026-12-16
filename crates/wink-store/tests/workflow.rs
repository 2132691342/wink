//! 工作流存储长链路：工作流、节点与运行记录的建改删、排序与软删除。

mod support;

use support::TempWork;

use wink_core::workflow::{WorkflowNodeKind, WorkflowRunStatus};

/// 工作流建改删、节点增删改与重排、运行记录追加摘要与结束。
#[test]
fn workflow_nodes_and_runs_flow() {
    let db = TempWork::new("workflow");
    let workflow = db.create_workflow("  整本书流水线  ", "从设定到正文").unwrap();
    assert_eq!(workflow.workflow_name, "整本书流水线");
    assert_eq!(workflow.target_chapter_count, 3);
    assert_eq!(workflow.created_by, "user");
    assert!(db.workflow(workflow.id).unwrap().is_some());

    let mut edited = workflow.clone();
    edited.workflow_name = "短篇流水线".to_owned();
    edited.target_chapter_count = 5;
    edited.is_enabled = false;
    db.update_workflow(&edited).unwrap();
    let back = db.workflow(workflow.id).unwrap().unwrap();
    assert_eq!(back.workflow_name, "短篇流水线");
    assert_eq!(back.target_chapter_count, 5);
    assert!(!back.is_enabled);

    let character = db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Character)
        .unwrap();
    let outline = db.create_workflow_node(workflow.id, WorkflowNodeKind::Outline).unwrap();
    let write = db.create_workflow_node(workflow.id, WorkflowNodeKind::Write).unwrap();
    assert_eq!(character.sort_order, 0);
    assert_eq!(outline.sort_order, 1);
    assert_eq!(write.sort_order, 2);
    assert_eq!(character.node_title, "人物素材节点");
    assert_eq!(write.node_word_count, 2000);
    assert!(write.is_auto_fix);
    let nodes = db.workflow_nodes(workflow.id).unwrap();
    assert_eq!(nodes.len(), 3);

    let mut changed = write.clone();
    changed.node_content = "多用短句".to_owned();
    changed.node_word_count = 3000;
    changed.is_auto_fix = false;
    db.update_workflow_node(&changed).unwrap();
    let reloaded = db.workflow_node(write.id).unwrap().unwrap();
    assert_eq!(reloaded.node_content, "多用短句");
    assert_eq!(reloaded.node_word_count, 3000);
    assert!(!reloaded.is_auto_fix);

    // 重排：把正文节点挪到最前。
    db.reorder_workflow_nodes(workflow.id, &[write.id, character.id, outline.id])
        .unwrap();
    let nodes = db.workflow_nodes(workflow.id).unwrap();
    assert_eq!(
        nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        [write.id, character.id, outline.id]
    );

    // 删除单个节点：软删除。
    db.delete_workflow_node(outline.id).unwrap();
    assert_eq!(db.workflow_nodes(workflow.id).unwrap().len(), 2);
    assert!(db.workflow_node(outline.id).unwrap().is_none());

    // 运行记录：创建、追加摘要、结束。
    let run = db.create_workflow_run(workflow.id).unwrap();
    assert_eq!(run.run_status, WorkflowRunStatus::Running);
    assert!(run.finished_at.is_none());
    db.append_workflow_run_summary(run.id, "章纲规划完成").unwrap();
    db.append_workflow_run_summary(run.id, "已写出第 1 章").unwrap();
    db.finish_workflow_run(run.id, WorkflowRunStatus::Completed, "全部完成")
        .unwrap();
    let finished = db.workflow_run(run.id).unwrap().unwrap();
    assert_eq!(finished.run_status, WorkflowRunStatus::Completed);
    assert_eq!(finished.run_summary, "全部完成");
    assert!(finished.finished_at.is_some());
    assert_eq!(db.workflow_runs(workflow.id, 8).unwrap().len(), 1);

    // 删除工作流：软删除，节点与运行记录一并隐藏。
    db.delete_workflow(workflow.id).unwrap();
    assert!(db.workflow(workflow.id).unwrap().is_none());
    assert!(db.workflow_nodes(workflow.id).unwrap().is_empty());
    assert!(db.workflow_runs(workflow.id, 8).unwrap().is_empty());
}
