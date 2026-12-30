# Agent Whiteboard 架构与流程

Agent Whiteboard 是一个本地桌面白板，用来把编码前的“逻辑对齐”从聊天记录里拿出来：外部 Coding Agent 通过 MCP 把当前项目目录登记为白板项目（或申请待审批），在项目下的画布上画流程图 / 时序图，并把不确定的地方标成红色“待确认”；人在白板上切换项目 / 画布 review、调整布局、填写决策；确认后的画布或所选子图再由 MCP 读回，作为编码阶段的强约束。

## 分层

| Crate | 角色 | 关键文件 |
| --- | --- | --- |
| `canvas-ir` | 零 UI 的纯数据核心：多项目工作区模型、画布模型、增量补丁与自动布局、选中上下文、工作区 / 画布 JSON 持久化与迁移、Mermaid 导出 | `workspace.rs` `flowchart.rs` `sequence.rs` `state.rs` `patch.rs` `context.rs` `persistence.rs` `mermaid.rs` `demo.rs` |
| `desktop-ui` | egui 桌面应用：顶栏、设置中心、左侧项目 / 画布栏（含待审批申请与更新圆点）、流程图 / 时序图画布、检视面板、主题、文件与项目 / 画布对话框、工作区与每画布自动保存，并在启动时托管 `mcp-bridge` | `app.rs` `project_panel.rs` `settings_center.rs` `flowchart_view.rs` `sequence_view.rs` `inspector.rs` `dialogs.rs` `theme.rs` `viewport.rs` `fonts.rs` `main.rs` |
| `mcp-bridge` | JSON-RPC 2.0 服务端与 9 个 MCP 工具（6 个可定向画布工具 + `request_add_project` / `list_canvases` / `create_canvas`）；Unix socket、localhost HTTP、stdio 桥 | `server.rs` `transport.rs` `bin/agent-whiteboard-mcp.rs` |

## 核心数据模型

- `Workspace`：`index: WorkspaceIndex` + `canvases: BTreeMap<String, CanvasState>`。UI 与 MCP 共享同一个 `Arc<RwLock<Workspace>>`。
- `WorkspaceIndex`：`projects: Vec<Project>`、`pending_requests: Vec<ProjectRequest>`、`settings: Settings { agent_project_mode: Approval | Direct }`、`active_project`、`active_canvas`。所有字段带 `#[serde(default)]`。
- `Project`：`id`（`p_<纳秒>_<序号>`，默认项目固定 `p_default`）、`name`、`path`（canonical 目录路径）、`canvases: Vec<CanvasMeta>`。**1 个项目 = 1 个 canonical 目录 = N 张画布**，第一张画布（`canvases[0]`）即主画布，每个项目至少保留 1 张画布。
- `CanvasMeta`：`id`（`c_<纳秒>_<序号>`，默认主画布固定 `c_main`）、`name`（同类画布允许重名，寻址优先 id）。`CanvasState` 按 id 存在 `Workspace.canvases`。
- `ProjectRequest`：`id`（`req_<纳秒>_<序号>`）、`name`、`path`（canonical 目录）、`requester: Option<String>`。
- `CanvasState`：`flowchart`、`sequence`、`selection`；每张画布一份独立状态。
- 流程图节点类型：`Goal` / `Logic` / `Decision` / `Impact` / `Task` / `Constraint`；`Task` 带 `Pending` / `Running` / `Done` / `Failed` 状态；边支持 `is_error_path` 与 `is_dangling`。
- 时序图：`Participant`（`Client` / `Service` / `Database` / `External`）+ `SequenceStep`（`Sync` / `Async`、结构化 `contract`、可选 `Alt` / `Loop` / `Opt` 分组）。
- 歧义规则：`ambiguity.is_some() && resolution.is_none()` 即未决，渲染为红色并带“待确认”徽标；`mark_ambiguity` 会清空已有 `resolution`。

## 系统架构流程图

```mermaid
flowchart TD
    Agent["外部 Coding Agent<br/>Claude Code / OpenCode"]
    Stdio["agent-whiteboard-mcp<br/>stdio 桥 · stdin ↔ Unix socket"]
    Http["HTTP 客户端<br/>POST /mcp · JSON-RPC 2.0"]

    subgraph App["agent-whiteboard 桌面常驻进程"]
        Transport["mcp-bridge 传输层<br/>Unix socket 0600 · HTTP 127.0.0.1:47653"]
        Server["McpServer · 9 个工具<br/>get_canvas_state · get_selected_context<br/>apply_flowchart_patch · apply_sequence_patch<br/>mark_ambiguity · export_mermaid<br/>request_add_project · list_canvases · create_canvas"]
        State["Arc&lt;RwLock&lt;Workspace&gt;&gt;<br/>WorkspaceIndex + 每画布 CanvasState"]
        Left["左侧项目栏 project_panel / project_rail<br/>待审批申请 · 项目 / 画布列表 · 更新圆点 · 未决徽标"]
        Settings["设置中心 settings_center<br/>Agent 申请新项目：待审批 / 直接创建 · 只读端点"]
        UI["desktop-ui · egui 主线程<br/>顶栏 · 双视图画布 · 检视面板 · 自动保存"]
        Transport --> Server
        Server <-->|读 / 写 Workspace| State
        State -->|notify → request_repaint| UI
        UI <-->|读写 / 通知重绘| State
        Left <-->|切换活动项目 / 画布 · 审批请求| State
        Settings <-->|切换 agent_project_mode| State
        Left --- UI
        Settings --- UI
    end

    Core["canvas-ir 纯数据核心<br/>workspace · model · patch / 自动布局 · selected_context · persistence / 迁移 · mermaid"]
    Disk[("本地数据目录<br/>workspace.json · projects/&lt;p&gt;/&lt;c&gt;.json · exports/*.mmd")]

    Agent -->|stdio JSON-RPC| Stdio -->|Unix socket| Transport
    Agent -->|HTTP JSON-RPC| Http -->|POST /mcp| Transport
    Server -->|项目 / 画布寻址 + 审批模式| Core
    UI -->|调用纯函数| Core
    Left -->|项目 / 画布 CRUD| Core
    UI -->|工作区 + 每画布自动保存| Disk
    Core --> Disk
```

写工具（`apply_flowchart_patch`、`apply_sequence_patch` 有实际变化时，`mark_ambiguity` 成功时，`create_canvas` 成功时，`request_add_project` 新建待审批请求 / 直接创建项目时）先拿写锁修改共享 `Workspace`，再调用注入的 `notify()`（即 `ctx.request_repaint()`）让 UI 立即重绘；读工具只拿读锁。`request_add_project` 命中已有项目或已有待审批请求时不通知。`mcp-bridge` 只通过 `Arc<RwLock<Workspace>>` 与回调工作，不直接依赖 egui。

## 核心闭环流程图

```mermaid
flowchart TD
    A0["0 · Agent 申请登记当前项目<br/>request_add_project(path, name, requester)"] --> M0{"设置中心<br/>Agent 申请新项目"}
    M0 -->|待审批| P0["生成 pending 请求<br/>notify → 左侧“待审批申请 (N)”"]
    P0 --> P1["人点“同意” → 创建项目 + 主画布<br/>自动切换 · 点“拒绝”则移除"]
    M0 -->|直接创建| D0["立即创建项目 + 主画布<br/>自动切换激活 · 返回 created"]
    P1 --> A1
    D0 --> A1["1 · Coding Agent 画图<br/>apply_flowchart_patch / apply_sequence_patch<br/>可带 project / canvas 定向非活动画布"]
    A1 --> B["自动布局 + 写目标画布<br/>只给新节点找空位，不动人摆好的节点"]
    B --> C["notify() → UI 立即重绘"]
    C --> C2["非活动画布被写入 / MCP 新建画布<br/>左侧显示 “●” 更新圆点，点开后清除"]
    C2 --> D["2 · Agent 标出歧义<br/>mark_ambiguity(target, id, question)"]
    D --> E["目标画布节点 / 步骤标红 · 待确认"]
    E --> F["3 · 人 review 白板<br/>左侧切换项目 / 画布 · 拖布局 · 编辑标签 / 契约 · 框选 · 右键增删 · 步骤排序"]
    F --> G{"还有未决歧义？"}
    G -->|有| H["人填 resolution + 确认决策<br/>红色清除 → 已消解"]
    H -->|继续 review| F
    G -->|没有| I["4 · Agent 回读已确认上下文<br/>get_selected_context（可定向）→ resolved_decisions"]
    I --> J["5 · 变成编码强约束<br/>整张画布或所选子图"]
    J --> K["export_mermaid（可定向）→ 交付 .mmd"]
    F -.->|工作区 / 画布变化后 500ms 防抖| Disk[("数据目录<br/>workspace.json + projects/<p>/<c>.json<br/>首次启动迁移旧 canvas.json 或退回 demo")]
```

## MCP 闭环序列图

```mermaid
sequenceDiagram
    autonumber
    participant A as Coding Agent
    participant M as McpServer
    participant W as Workspace
    participant U as egui UI（左侧面板 / 设置中心）
    participant H as 人（review）

    A->>M: initialize · tools/list（9 个工具）
    A->>M: tools/call request_add_project(path)
    M->>W: 写锁 · 按 canonical 路径去重 + 读取 agent_project_mode
    alt 待审批模式
        W-->>M: Pending(request_id, name)
        M->>U: notify() → request_repaint()
        U-->>H: 左侧“待审批申请 (N)” · 同意 / 拒绝
        H->>U: 点“同意”
        U->>W: approve_request → 创建项目 + 主画布并设为活动
        U->>W: 原子写 workspace.json + 新画布文件
    else 直接创建模式
        W-->>M: Created(project_id, canvas_id, name)
        M->>U: notify() → request_repaint()
        U-->>H: 自动切换到新项目 / 主画布
    end
    A->>M: tools/call request_add_project(path) 再次调用
    M-->>A: status = existing（project_id / canvas_id）
    A->>M: tools/call list_canvases(project)
    M->>W: 读锁 · find_project
    W-->>M: canvases（is_main）
    A->>M: tools/call create_canvas(project, name)
    M->>W: 写锁 · 新建空画布（不改活动画布）
    M->>U: notify() → request_repaint()
    U-->>H: 新画布行 “●” 更新圆点
    A->>M: tools/call apply_flowchart_patch(project, canvas, 补丁)
    M->>W: 写锁 · resolve_target → canvas_mut(目标)
    W-->>M: PatchOutcome（auto_placed / warnings）
    M->>U: notify() → request_repaint()
    A->>M: tools/call mark_ambiguity(project, canvas, target, id, question)
    M->>W: 写锁 · resolve_target → 写 ambiguity 并清空 resolution
    M->>U: notify() → request_repaint()
    U-->>H: 目标画布标红 + “待确认”徽标
    H->>U: 切到该画布，填 resolution，点“确认决策”
    U->>W: 写 resolution
    Note over U,H: autosave：差异持续 500ms 防抖 → workspace.json + 脏画布 JSON
    A->>M: tools/call get_selected_context(project, canvas)
    M->>W: 读锁 · resolve_target → selected_context()
    W-->>M: SelectedContext
    M-->>A: resolved_decisions（人的决策）
    A->>M: tools/call export_mermaid(project, canvas, diagram)
    M-->>A: Mermaid 文本
```

## 关键机制

1. **增量补丁与自动布局**：`apply_flowchart_patch` 只处理传入的增删改项；新增节点缺位置或与已有节点重叠时，才在网格上找空位，已有节点不会被移动。删除节点会级联删除相连边。缺字段、重复 id、未知 id 等记入 `warnings`，不抛协议错误。
2. **项目 / 画布寻址（`Workspace::resolve_target`）**：前 6 个 MCP 工具的 `project` / `canvas` 均为可选字符串（缺省、`null`、空白视作未提供，非字符串报工具错误）。两者都省略 → UI 当前活动项目 + 画布；无活动画布时返回固定错误 `No active canvas: create or select a project first.`。只给 `project` → 该项目第一张画布（主画布），与 UI 活动画布无关；`project` 可按项目 id 或原始 / canonical 目录路径匹配（`find_project`）。`project` + `canvas` → 项目内先按 id、再按名字匹配，重名报 `画布名称不唯一，请使用画布 ID`。只给 `canvas` → 全局先按 id、再按名字匹配，只有全工作区唯一同名才成功。其他错误：`项目不存在`、`画布不存在`、`项目没有画布`、`当前没有活动项目`、`当前没有活动画布`。
3. **项目申请与审批**：
   - `request_add_project` 先 canonical 化 `path`（必须存在且是目录，否则工具错误），按 canonical 路径幂等：已有项目 → `RequestOutcome::Existing`（返回项目与主画布 id，不通知）；已有同路径待审批请求 → 返回同一 `request_id` 的 `Pending`（不新增、不通知）；否则按设置决定：待审批模式写入 `pending_requests`（名字缺省取目录名，`requester` 去空白存 `Option`）并返回 `pending`；直接创建模式走 `create_project` + `set_active` 并返回 `created`。状态切换只影响新申请，已存在的待审批请求仍保留。
   - 人在左侧面板顶部“待审批申请 (N)”区块点“同意” → `approve_request` 创建项目 + 主画布并 `set_active`，随后立即保存并展开新项目；点“拒绝” → `reject_request` 移除请求。审批失败（如目录已被登记）在状态栏显示 `审批失败: <err>`。
   - 左侧面板待审批区块有独立于项目列表的标题、卡片（项目名、可选 `来源: <requester>`、截断路径 + 悬停完整路径）与 `同意` / `拒绝` 按钮。
4. **工作区持久化与迁移**：数据目录优先级 `AGENT_WHITEBOARD_DATA_DIR` > 若设置了 `AGENT_WHITEBOARD_CANVAS` 则取 `<该路径>.workspace` > 平台配置目录下的 `agent-whiteboard/`。布局：`workspace.json`（`WorkspaceIndex`）、`projects/<project_id>/<canvas_id>.json`（每张画布）、`exports/`（Mermaid 导出默认落点 `<canvas_id>-flowchart.mmd` / `<canvas_id>-sequence.mmd`）。所有写入都是原子写（`<path>.tmp` → rename），`save_workspace_index` 与 `save_workspace_canvas` 分离。首次启动（无 `workspace.json`）时：读取遗留画布（`AGENT_WHITEBOARD_CANVAS` 或 `<数据目录>/canvas.json`）或退回 demo，创建默认项目“默认项目”（`p_default`，路径取遗留画布所在目录的 canonical，否则数据目录自身）+ 主画布“主画布”（`c_main`），写出 `workspace.json` 与画布文件，遗留 `canvas.json` 原样保留不再读写。已有 `workspace.json` 时以工作区为准；缺失 / 损坏的画布文件回退为空画布，无效的 `active_project` / `active_canvas` 自动规范化。导出 Mermaid 写到 `exports/`。
5. **每画布自动保存**：UI 每帧对所有画布与 `WorkspaceIndex` 做 JSON 快照并与上次保存值比较；只要有差异，持续 500ms 防抖后一次性落盘：脏画布各写各自的 `projects/<project_id>/<canvas_id>.json`，索引变化写 `workspace.json`。手动“保存”立即全量写。状态栏显示 `已保存` / `保存中…` / `保存失败: …`（含“失败”即红色）。
6. **更新圆点（unread dots）**：`WhiteboardApp.unread_canvases` 是会话内 `HashSet<String>`，不落盘。自动保存 / 保存前的脏扫描中，任何**不是当前活动画布**、且 JSON 与 `saved_canvases` 不同的画布（包括 MCP 新建、尚未保存的画布）会被标记为未读；画布行显示 primary 色 “●”（tooltip `Agent 有新更新`），所属项目行也显示 “●”（tooltip `项目内有新更新`）。画布成为活动画布（UI 切换、外部活动变化、审批 / 直接创建自动切换）或画布 / 项目被移除时清除对应未读。UI 每次帧首跟踪外部活动项目 / 画布变化：展开新活动项目、清除其未读、活动画布变化时清空检视面板草稿。
7. **项目 / 画布 CRUD 规则**：新建 / 重命名项目与画布的名称去空白后不能为空；项目路径 canonical 去重；创建画布默认名 `画布 N`（画布数 + 1），允许重名（寻址靠 id）；每个项目至少保留一张画布（删除最后一张报 `每个项目至少保留一张画布`）；删除活动画布后活动切回该项目的首张画布，删除项目会同时移除其全部画布并规范化活动对（删空后工作区无活动画布）。移除项目 / 画布走确认对话框：默认“仅从列表移除”不删磁盘文件；点“移除并删除文件”会先进入二次确认（armed），再次点击才删除 `projects/` 下对应画布文件（校验路径分量、拒绝越界），项目移除时还会尝试删除空的 `projects/<project_id>` 目录。
8. **选中上下文**：`selected_context` 根据目标 `CanvasState.selection` 收集选中节点 / 步骤、它们之间的边、与选中节点相连的 `Constraint`，并把已解决与未解决的决策分别放进 `resolved_decisions` / `unresolved_decisions`。
9. **三种接入方式**：stdio 桥（`agent-whiteboard-mcp`，stdin 行 ↔ Unix socket 行）、Unix socket 直连、HTTP `POST http://127.0.0.1:47653/mcp`（同端口还有 `GET /health` 与 `OPTIONS`）。Unix socket 默认取 `AGENT_WHITEBOARD_SOCKET`，否则 `$XDG_RUNTIME_DIR/agent-whiteboard.sock` 或临时目录；HTTP 端口取 `AGENT_WHITEBOARD_HTTP_PORT`，被占用时回退到临时端口，实际地址显示在顶栏 MCP 状态 tooltip 与设置中心。
10. **MCP 工具（9 个，固定顺序）**：`get_canvas_state`、`get_selected_context`、`apply_flowchart_patch`、`apply_sequence_patch`、`mark_ambiguity`、`export_mermaid`、`request_add_project`、`list_canvases`、`create_canvas`。协议支持 `initialize`、`ping`、`tools/list`、`tools/call`，通知不返回响应。
11. **设置中心**：顶栏“设置”按钮打开居中、不可折叠 / 不可缩放的 `egui::Window`（最小宽 460）；“Agent 申请新项目”用可选按钮切换 `Approval`（待审批，默认）/ `Direct`（直接创建），即时写回 `workspace.json`；“只读信息”以只读多行文本框显示工作区数据目录、`workspace.json` 路径与 MCP 端点（Unix socket / HTTP / 9 个工具名）。顶栏 tooltip 列出同样的 9 个工具名。
12. **桌面交互**：左侧项目栏可折叠成 40px 窄栏（`project_panel` ↔ `project_rail`），顶栏显示 `项目 / 画布` 副标题与当前保存状态；流程图视图支持拖动、平移、滚轮缩放、Fit View、Shift 框选、右键增删、锚点拖线、双击内联编辑；时序图视图支持步骤拖动排序、双击切换 Sync / Async、Fit View。右侧检视面板可编辑标签、类型、状态、`code_ref`、契约与分组，并填写 resolution、点击“确认决策”。主题支持白天 / 黑夜 / 系统三档。打开 / 另存为 / 导出 Mermaid 对话框保持可用；“打开…”会把画布文件导入为一个新项目（目录取文件所在目录的 canonical 路径）。

## 验证

- `cargo build --workspace`
- `cargo test --workspace`（当前 98 个测试：canvas-ir 81、mcp-bridge 单元 12、传输端到端 5）
- `cargo clippy --workspace --all-targets`

更完整的 MCP 接入示例与故障排查见 [`docs/mcp-integration.md`](mcp-integration.md)。
