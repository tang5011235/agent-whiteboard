use crate::flowchart::{FlowEdge, FlowNode, Flowchart, NodeKind, TaskStatus};
use crate::sequence::{
    Contract, ContractError, GroupKind, Participant, ParticipantKind, SequenceDiagram,
    SequenceStep, StepGroup, StepMode,
};
use crate::state::{CanvasState, Selection};

pub fn demo_canvas() -> CanvasState {
    let nodes = vec![
        FlowNode {
            id: "n_goal".to_string(),
            kind: NodeKind::Goal,
            label: "登录鉴权重构".to_string(),
            pos: [330.0, 20.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_parse_jwt".to_string(),
            kind: NodeKind::Logic,
            label: "解析 JWT & 校验签名".to_string(),
            pos: [350.0, 140.0],
            code_ref: Some("src/auth.ts:12-45".to_string()),
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_token_valid".to_string(),
            kind: NodeKind::Decision,
            label: "Token 有效？".to_string(),
            pos: [330.0, 280.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_401".to_string(),
            kind: NodeKind::Logic,
            label: "返回 401 & 清除 Cookie".to_string(),
            pos: [20.0, 280.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_middleware".to_string(),
            kind: NodeKind::Impact,
            label: "鉴权中间件 · 6 处调用方".to_string(),
            pos: [330.0, 430.0],
            code_ref: Some("src/auth/middleware.ts:12-45".to_string()),
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_refresh_task".to_string(),
            kind: NodeKind::Task,
            label: "Refresh Token 轮转".to_string(),
            pos: [330.0, 570.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: Some(TaskStatus::Running),
        },
        FlowNode {
            id: "n_compat_task".to_string(),
            kind: NodeKind::Task,
            label: "旧 Token 兼容层".to_string(),
            pos: [640.0, 420.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: Some(TaskStatus::Done),
        },
        FlowNode {
            id: "n_constraint".to_string(),
            kind: NodeKind::Constraint,
            label: "Refresh Token 单次使用，重放即吊销".to_string(),
            pos: [620.0, 560.0],
            code_ref: None,
            ambiguity: None,
            resolution: None,
            status: None,
        },
        FlowNode {
            id: "n_concurrent_refresh".to_string(),
            kind: NodeKind::Decision,
            label: "并发刷新策略？".to_string(),
            pos: [20.0, 560.0],
            code_ref: None,
            ambiguity: Some(
                "两个标签页同时刷新时：复用同一个新 Token，还是全部吊销？".to_string(),
            ),
            resolution: None,
            status: None,
        },
    ];

    let edges = vec![
        FlowEdge {
            id: "e_goal_jwt".to_string(),
            from: "n_goal".to_string(),
            to: "n_parse_jwt".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_jwt_valid".to_string(),
            from: "n_parse_jwt".to_string(),
            to: "n_token_valid".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_invalid".to_string(),
            from: "n_token_valid".to_string(),
            to: "n_401".to_string(),
            label: "无效".to_string(),
            is_error_path: true,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_valid".to_string(),
            from: "n_token_valid".to_string(),
            to: "n_middleware".to_string(),
            label: "有效".to_string(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_dangling_refresh".to_string(),
            from: "n_token_valid".to_string(),
            to: "n_missing_expiry".to_string(),
            label: "缺少分支：刷新过期处理".to_string(),
            is_error_path: false,
            is_dangling: true,
        },
        FlowEdge {
            id: "e_mw_task".to_string(),
            from: "n_middleware".to_string(),
            to: "n_refresh_task".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_task_constraint".to_string(),
            from: "n_refresh_task".to_string(),
            to: "n_constraint".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_ambig_task".to_string(),
            from: "n_concurrent_refresh".to_string(),
            to: "n_refresh_task".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
        FlowEdge {
            id: "e_mw_compat".to_string(),
            from: "n_middleware".to_string(),
            to: "n_compat_task".to_string(),
            label: String::new(),
            is_error_path: false,
            is_dangling: false,
        },
    ];

    let participants = vec![
        Participant {
            id: "p_client".to_string(),
            label: "Client · 浏览器".to_string(),
            kind: ParticipantKind::Client,
            code_ref: None,
        },
        Participant {
            id: "p_gateway".to_string(),
            label: "API Gateway".to_string(),
            kind: ParticipantKind::Service,
            code_ref: None,
        },
        Participant {
            id: "p_auth".to_string(),
            label: "Auth Service".to_string(),
            kind: ParticipantKind::Service,
            code_ref: Some("src/auth/service.ts".to_string()),
        },
        Participant {
            id: "p_redis".to_string(),
            label: "Redis".to_string(),
            kind: ParticipantKind::Database,
            code_ref: None,
        },
        Participant {
            id: "p_oauth".to_string(),
            label: "OAuth Provider".to_string(),
            kind: ParticipantKind::External,
            code_ref: None,
        },
    ];

    let steps = vec![
        SequenceStep {
            id: "s_login".to_string(),
            from: "p_client".to_string(),
            to: "p_gateway".to_string(),
            label: "POST /auth/login".to_string(),
            mode: StepMode::Sync,
            contract: Some(Contract {
                request: Some("{ email, password }".to_string()),
                response: Some("{ access, refresh }".to_string()),
                errors: vec![ContractError {
                    code: "401".to_string(),
                    desc: "INVALID_CREDENTIALS".to_string(),
                }],
            }),
            group: None,
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_gateway_login".to_string(),
            from: "p_gateway".to_string(),
            to: "p_auth".to_string(),
            label: "login(email, password)".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: None,
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_get_user".to_string(),
            from: "p_auth".to_string(),
            to: "p_redis".to_string(),
            label: "GET user:{id}".to_string(),
            mode: StepMode::Sync,
            contract: Some(Contract {
                request: None,
                response: Some("{ id, hash, role }".to_string()),
                errors: vec![],
            }),
            group: None,
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_ok".to_string(),
            from: "p_auth".to_string(),
            to: "p_gateway".to_string(),
            label: "200 {access, refresh}".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: Some(StepGroup {
                id: "g_auth".to_string(),
                kind: GroupKind::Alt,
                condition: "凭证有效".to_string(),
            }),
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_set_refresh".to_string(),
            from: "p_auth".to_string(),
            to: "p_redis".to_string(),
            label: "SET refresh:{jti} TTL 7d".to_string(),
            mode: StepMode::Async,
            contract: None,
            group: Some(StepGroup {
                id: "g_auth".to_string(),
                kind: GroupKind::Alt,
                condition: "凭证有效".to_string(),
            }),
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_401".to_string(),
            from: "p_auth".to_string(),
            to: "p_gateway".to_string(),
            label: "401 INVALID_CREDENTIALS".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: Some(StepGroup {
                id: "g_denied".to_string(),
                kind: GroupKind::Alt,
                condition: "凭证无效 / 过期".to_string(),
            }),
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_cookie".to_string(),
            from: "p_gateway".to_string(),
            to: "p_client".to_string(),
            label: "Set-Cookie: refresh=…".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: None,
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_refresh".to_string(),
            from: "p_client".to_string(),
            to: "p_gateway".to_string(),
            label: "POST /auth/refresh".to_string(),
            mode: StepMode::Sync,
            contract: Some(Contract {
                request: Some("{ refreshToken: string }".to_string()),
                response: Some("{ accessToken: string; refreshToken: string }".to_string()),
                errors: vec![
                    ContractError {
                        code: "401".to_string(),
                        desc: "TOKEN_EXPIRED".to_string(),
                    },
                    ContractError {
                        code: "409".to_string(),
                        desc: "REFRESH_REUSED".to_string(),
                    },
                ],
            }),
            group: None,
            ambiguity: Some(
                "两个标签页同时刷新时：复用同一个新 Token，还是全部吊销？".to_string(),
            ),
            resolution: None,
        },
        SequenceStep {
            id: "s_rotate".to_string(),
            from: "p_gateway".to_string(),
            to: "p_auth".to_string(),
            label: "rotateRefresh(token)".to_string(),
            mode: StepMode::Sync,
            contract: None,
            group: None,
            ambiguity: None,
            resolution: None,
        },
        SequenceStep {
            id: "s_revoke".to_string(),
            from: "p_auth".to_string(),
            to: "p_oauth".to_string(),
            label: "revoke(oldToken)".to_string(),
            mode: StepMode::Async,
            contract: None,
            group: None,
            ambiguity: None,
            resolution: None,
        },
    ];

    CanvasState {
        flowchart: Flowchart { nodes, edges },
        sequence: SequenceDiagram {
            participants,
            steps,
        },
        selection: Selection::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_canvas_round_trips_through_json() {
        let canvas = demo_canvas();
        let json = serde_json::to_string(&canvas).unwrap();
        let decoded: CanvasState = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, canvas);
    }

    #[test]
    fn demo_includes_all_kinds_and_task_statuses() {
        let canvas = demo_canvas();

        for kind in [
            NodeKind::Goal,
            NodeKind::Logic,
            NodeKind::Decision,
            NodeKind::Impact,
            NodeKind::Task,
            NodeKind::Constraint,
        ] {
            assert!(
                canvas.flowchart.nodes.iter().any(|node| node.kind == kind),
                "missing node kind {kind:?}"
            );
        }

        for kind in [
            ParticipantKind::Client,
            ParticipantKind::Service,
            ParticipantKind::Database,
            ParticipantKind::External,
        ] {
            assert!(
                canvas
                    .sequence
                    .participants
                    .iter()
                    .any(|participant| participant.kind == kind),
                "missing participant kind {kind:?}"
            );
        }

        assert!(canvas.flowchart.nodes.iter().any(|node| {
            node.kind == NodeKind::Task && node.status == Some(TaskStatus::Running)
        }));
        assert!(canvas.flowchart.nodes.iter().any(|node| {
            node.kind == NodeKind::Task && node.status == Some(TaskStatus::Done)
        }));
    }

    #[test]
    fn demo_includes_ambiguities_error_path_and_dangling_edge() {
        let canvas = demo_canvas();

        assert!(canvas
            .flowchart
            .nodes
            .iter()
            .any(|node| node.has_unresolved_ambiguity()));
        assert!(canvas
            .sequence
            .steps
            .iter()
            .any(|step| step.has_unresolved_ambiguity()));
        assert!(canvas.flowchart.edges.iter().any(|edge| edge.is_error_path));
        assert!(canvas.flowchart.edges.iter().any(|edge| edge.is_dangling));
    }

    #[test]
    fn demo_edges_and_steps_reference_existing_ids() {
        let canvas = demo_canvas();

        for edge in canvas
            .flowchart
            .edges
            .iter()
            .filter(|edge| !edge.is_dangling)
        {
            assert!(
                canvas.flowchart.nodes.iter().any(|node| node.id == edge.from),
                "edge {} has unknown from {}",
                edge.id,
                edge.from
            );
            assert!(
                canvas.flowchart.nodes.iter().any(|node| node.id == edge.to),
                "edge {} has unknown to {}",
                edge.id,
                edge.to
            );
        }

        for step in &canvas.sequence.steps {
            assert!(
                canvas
                    .sequence
                    .participants
                    .iter()
                    .any(|participant| participant.id == step.from),
                "step {} has unknown from {}",
                step.id,
                step.from
            );
            assert!(
                canvas
                    .sequence
                    .participants
                    .iter()
                    .any(|participant| participant.id == step.to),
                "step {} has unknown to {}",
                step.id,
                step.to
            );
        }
    }

    #[test]
    fn clear_selection_empties_selection() {
        let mut canvas = demo_canvas();
        canvas.selection.nodes.push("n_goal".to_string());
        canvas.selection.edges.push("e_goal_jwt".to_string());
        canvas.selection.steps.push("s_login".to_string());

        canvas.clear_selection();

        assert!(canvas.selection.nodes.is_empty());
        assert!(canvas.selection.edges.is_empty());
        assert!(canvas.selection.steps.is_empty());
    }
}
