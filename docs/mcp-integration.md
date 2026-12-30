# Agent Whiteboard MCP 接入指南（多项目版）

桌面端 `agent-whiteboard` 常驻进程内置 MCP server，外部 Coding Agent（Claude Code、OpenCode 等）可以通过 MCP 读取 / 修改白板上的某个项目 / 某张画布、标记歧义、导出 Mermaid，并通过 `request_add_project` 申请把当前编码目录登记为白板项目。本文档描述多项目架构、三种接入方式、默认端点与环境变量、数据目录布局、9 个工具、设置中心的审批模式、客户端配置、典型闭环示例以及故障排查。

## 架构简述

```text
┌──────────────────────────────────────────────────────────────┐
│ agent-whiteboard（桌面 app 常驻进程）                         │
│   ├─ egui UI：顶栏 / 设置中心 / 左侧项目与画布栏 / 检视面板    │
│   ├─ McpServer（9 个工具）                                   │
│   ├─ Unix socket listener                                    │
│   └─ HTTP listener: POST /mcp                                │
│         ▲                                                    │
│         │ 共享 Arc<RwLock<Workspace>>                         │
│         │ 写操作后 notify() →                                │
│         └─ egui ctx.request_repaint()                        │
└──────────────────────────────────────────────────────────────┘
        ▲                         ▲
        │ Unix socket             │ HTTP POST /mcp
┌───────────────────────┐   ┌──────────────────────────┐
│ agent-whiteboard-mcp  │   │ Claude Code / OpenCode   │
│ （stdio 桥，stdin ↔   │   │ （remote HTTP 模式）     │
│  Unix socket）        │   └──────────────────────────┘
└───────────────────────┘
        ▲
        │ stdio JSON-RPC
┌────────────────────────────┐
│ MCP 客户端（Claude Code、   │
│ OpenCode 等 local 模式）    │
└────────────────────────────┘
```

- `WhiteboardApp::new` 在 `desktop-ui` 内加载 `Workspace`（`workspace.json` + 每张画布 JSON），再调用 `mcp_bridge::transport::start_bridge(state.clone(), notify, BridgeConfig::default())`：后台线程 + tokio runtime 监听 Unix socket 和 HTTP，不阻塞 egui UI 线程（`start_bridge` 只在启动握手时短暂等待绑定结果，超时 5 秒）。
- MCP server 与 UI 共享同一个 `Arc<RwLock<Workspace>>`。`Workspace` 包含 `index`（项目 / 画布元数据、待审批请求、设置、当前活动项目与画布）和 `canvases: BTreeMap<String, CanvasState>`（按画布 id 索引的实际画布状态）。
- 写工具（`apply_flowchart_patch`、`apply_sequence_patch` 有实际变化时，`mark_ambiguity` 成功后，`create_canvas` 成功后，`request_add_project` 新建待审批请求 / 直接创建项目时）调用回调 `notify()`（即 `ctx.request_repaint()`）让 UI 立即重绘；读取类工具（`get_canvas_state`、`get_selected_context`、`export_mermaid`、`list_canvases`）只拿读锁、不触发重绘；`request_add_project` 命中已有项目或已有待审批请求时不触发重绘。
- 左侧项目栏（可折叠）列出所有项目及其画布，顶部有“待审批申请 (N)”区块（同意 / 拒绝），画布行与项目行带未决歧义数徽标；MCP 在后台画布上的写入或通过 MCP 新建的画布会在左侧对应条目上显示 primary 色 “●” 更新圆点，切换到该画布后圆点清除（仅会话内状态，不落盘）。
- 顶栏“设置”按钮打开居中的“设置中心”窗口：全局设置“Agent 申请新项目”（待审批 / 直接创建）持久化到 `workspace.json` 的 `settings.agent_project_mode`；窗口内只读显示工作区数据目录、工作区索引文件与 MCP 端点（Unix socket / HTTP / 9 个工具名）。
- 三种接入方式：
  1. **stdio 桥**：`agent-whiteboard-mcp` 从 stdin 读取 JSON-RPC 行，转发到 app 的 Unix socket，把响应写回 stdout。适合只支持 stdio 的 MCP 客户端。
  2. **Unix socket 直连**：客户端直接连接 socket，按行（换行分隔 JSON）收发 JSON-RPC。
  3. **HTTP**：`POST http://127.0.0.1:47653/mcp`，支持单条 JSON-RPC 消息或批量数组；同一端口还提供 `GET /health`（返回 `ok`）和 `OPTIONS`（204 CORS 预检）。

## 默认端点与环境变量

| 通道 / 配置 | 默认值 | 覆盖方式 | 说明 |
| --- | --- | --- | --- |
| Unix socket | `default_socket_path()`：`$XDG_RUNTIME_DIR/agent-whiteboard.sock`，否则 `<临时目录>/agent-whiteboard.sock`（Linux 通常为 `/tmp/agent-whiteboard.sock`） | 环境变量 `AGENT_WHITEBOARD_SOCKET`（非空时优先） | 权限 `0600`；app 启动时会先删除同路径的旧 socket 文件再重新绑定；stdio 桥与 app 读取同一套路径解析逻辑 |
| HTTP | `POST http://127.0.0.1:47653/mcp`（默认端口 `47653`） | 环境变量 `AGENT_WHITEBOARD_HTTP_PORT`（非法值忽略），或 `BridgeConfig.http_port` | 端口被占用时自动回退到 `127.0.0.1:0` 临时端口；真实地址显示在顶栏 MCP 状态 tooltip 与设置中心的“MCP 端点”中（`HTTP: http://<addr>/mcp`） |
| stdio 桥 | `target/debug/agent-whiteboard-mcp`（仓库根目录为 workspace target） | 重新构建：`cargo build -p mcp-bridge` | 读取 `AGENT_WHITEBOARD_SOCKET`（或默认路径）连接 app；app 未启动时向 stderr 输出错误并以退出码 1 结束 |
| 工作区数据目录 | 平台配置目录下的 `agent-whiteboard/`（Linux 为 `$XDG_CONFIG_HOME/agent-whiteboard` 或 `~/.config/agent-whiteboard`；否则 `./agent-whiteboard`） | 环境变量 `AGENT_WHITEBOARD_DATA_DIR`（非空时优先） | 存放 `workspace.json`、`projects/<project_id>/<canvas_id>.json` 与 `exports/`；隔离 QA 实例首选此变量 |
| 遗留画布文件 | 若设置了 `AGENT_WHITEBOARD_CANVAS` 则指向该 JSON 文件；否则为 `<数据目录>/canvas.json` | 环境变量 `AGENT_WHITEBOARD_CANVAS`（兼容旧配置） | 仅在 `<数据目录>/workspace.json` 尚不存在时作为首次迁移来源；迁移后旧文件保持原样不再读写。当 `AGENT_WHITEBOARD_DATA_DIR` 未设置而 `AGENT_WHITEBOARD_CANVAS` 已设置时，数据目录取其值加 `.workspace` 后缀（如 `/tmp/aw-qa.json` → `/tmp/aw-qa.json.workspace`） |
| `XDG_RUNTIME_DIR` | 默认 socket 所在目录 | 系统设置 | 仅影响默认 socket 路径 |

## 数据目录布局

所有白板数据都写在数据目录内，**不会在用户的项目目录里创建任何文件**（项目目录只以 canonical 路径登记在索引里）：

```text
<data_dir>/
  workspace.json                    # WorkspaceIndex：projects / pending_requests / settings / active_project / active_canvas
  projects/
    <project_id>/
      <canvas_id>.json              # 单张画布的 CanvasState
  exports/
    <canvas_id>-flowchart.mmd       # 导出对话框“保存为 .mmd”的默认落点
    <canvas_id>-sequence.mmd
```

- `workspace.json` 字段：`projects: [{ id, name, path, canvases: [{ id, name }] }]`、`pending_requests: [{ id, name, path, requester }]`、`settings: { agent_project_mode: "approval" | "direct" }`、`active_project`、`active_canvas`。所有字段都有 `#[serde(default)]`，旧索引缺字段也能加载。第一个画布（`canvases[0]`）即该项目的“主画布”。
- 1 个项目 = 1 个 canonical 目录 = N 张画布；每个项目至少保留 1 张画布。项目 id 形如 `p_<纳秒>_<序号>`，画布 id 形如 `c_<纳秒>_<序号>`，请求 id 形如 `req_<纳秒>_<序号>`；首次初始化的默认项目固定使用 `p_default` / `c_main`，项目名“默认项目”、画布名“主画布”。
- `workspace.json` 与每张画布文件都采用原子写（写 `<path>.tmp` 再 rename）；UI 逐帧比较 `WorkspaceIndex` 与每张画布 JSON 的序列化结果，差异持续 500ms 防抖后落盘 —— 索引变化写 `workspace.json`，每张脏画布各自写 `projects/<project_id>/<canvas_id>.json`。
- **旧 `canvas.json` 迁移**：当 `<data_dir>/workspace.json` 不存在时，app 会创建数据目录，读取遗留画布文件（`AGENT_WHITEBOARD_CANVAS` 或 `<data_dir>/canvas.json`）作为默认项目“默认项目”的主画布“主画布”（`c_main`）；遗留文件不存在或解析失败则退回 demo 画布。默认项目的 `path` 取遗留画布所在目录的 canonical 路径（遗留文件缺失时为数据目录本身的 canonical 路径）。迁移会写出 `workspace.json` 和 `projects/p_default/c_main.json`，**旧 `canvas.json` 原样保留、不再被读写**。一旦 `workspace.json` 存在，以工作区为准，不再读取遗留画布。
- 加载时若某张画布文件缺失或损坏，该画布回退为空 `CanvasState`（`workspace.json` 里的元数据保留）；`active_project` / `active_canvas` 指向无效时自动规范化到有效项目 / 主画布。

## 协议要点

- JSON-RPC 2.0。支持的方法：`initialize`、`ping`、`tools/list`、`tools/call`。
- `initialize` 回显请求中的 `protocolVersion`（缺省为 `2025-06-18`），返回 `capabilities: { "tools": {} }` 与 `serverInfo: { "name": "agent-whiteboard", "version": "0.1.0" }`。
- 通知（没有 `id` 或 `id: null`，例如 `notifications/initialized`）不返回响应；HTTP 下仅含通知的批量请求返回 `202 Accepted`。
- 工具调用结果统一为 `{"content":[{"type":"text","text":"..."}],"isError":false}`；工具级错误（未知 id、参数不合法、目标解析失败、非法 diagram 等）通过 `result.isError: true` 返回，文本在 `content[0].text` 中。
- JSON-RPC 协议错误使用标准错误码：`-32700` Parse error、`-32600` Invalid Request、`-32601` Method not found、`-32602` Invalid params（含未知工具名）。

## 9 个工具

工具顺序固定（`tools/list` 返回）：前 6 个保持原顺序，后 3 个为多项目新增：

| name | 参数 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `get_canvas_state` | 可选 `project`、`canvas`（见“目标解析规则”） | 完整 `CanvasState` JSON 文本：`flowchart`、`sequence`、`selection` | 只读；返回目标画布的完整 Canvas IR。 |
| `get_selected_context` | 可选 `project`、`canvas` | `SelectedContext` 格式化 JSON 文本：`selection`、`flowchart{nodes,edges,constraints,resolved_decisions,unresolved_decisions}`、`sequence{participants,steps,resolved_decisions,unresolved_decisions}` | 只读；返回目标画布的选中节点 / 步骤、相连边、关联 Constraint 约束以及已解决 / 未解决决策（人在 UI 中确认的决策出现在 `resolved_decisions`）。 |
| `apply_flowchart_patch` | 可选 `project`、`canvas`；全部可选数组：`add_nodes`、`update_nodes`、`remove_nodes`、`add_edges`、`update_edges`、`remove_edges`（见下方字段细节） | `PatchOutcome` 格式化 JSON 文本：`added_nodes`、`updated_nodes`、`removed_nodes`、`added_edges`、`updated_edges`、`removed_edges`、`cascade_removed_edges`、`auto_placed[{id,pos}]`、`warnings[]` | 增量修改目标画布的流程图；自动布局只给新增 / 未定位 / 重叠节点找空位，**不会移动已有节点**；删除节点会级联删除相连边；缺字段、重复 id、未知 id 记入 `warnings` 而非协议错误；有变化时触发 UI 重绘。 |
| `apply_sequence_patch` | 可选 `project`、`canvas`；全部可选：`add_participants`、`update_participants`、`remove_participants`、`add_steps`、`update_steps`、`remove_steps`、`move_step{id,index}`（见下方字段细节） | `SequencePatchOutcome` 格式化 JSON 文本：`added_participants`、`updated_participants`、`removed_participants`、`added_steps`、`updated_steps`、`removed_steps`、`moved_steps`、`warnings[]` | 增量修改目标画布的时序图；`move_step` 把指定步骤移动到 0 起始的 `index`；问题记入 `warnings`；有变化时触发 UI 重绘。 |
| `mark_ambiguity` | 可选 `project`、`canvas`；必填：`target`（`"node"` 或 `"step"`）、`id`、`question` | 文本 `{"id":"<id>","ok":true,"target":"<target>"}` | 给目标画布的节点 / 步骤挂上未决问题（UI 标红显示“待确认”），并清除已有 `resolution`；id 不存在或参数不合法时 `isError: true`；成功后触发 UI 重绘。 |
| `export_mermaid` | 可选 `project`、`canvas`、`diagram`（`"flowchart"` 或 `"sequence"`，默认 `"flowchart"`） | Mermaid 文本（流程图 `flowchart TD` / 时序图 `sequenceDiagram`） | 只读；导出目标画布；非法 `diagram` 值返回 `isError: true`。 |
| `request_add_project` | 必填 `path`；可选 `name`、`requester` | 格式化 JSON 文本：`{"status":"pending","request_id","name"}` / `{"status":"existing","project_id","canvas_id","name"}` / `{"status":"created","project_id","canvas_id","name"}` | 把 Agent 当前项目目录登记为白板项目。行为由设置中心“Agent 申请新项目”模式决定：待审批模式生成待审批请求（左侧面板点同意后才创建项目与主画布）；直接创建模式立即创建并激活项目与主画布。按 canonical 路径幂等：已有项目 → `existing`；已有待审批路径 → 返回同一 `request_id` 的 `pending`（不重复、不通知重绘）。 |
| `list_canvases` | 必填 `project`（项目 id 或 canonical 目录路径） | 格式化 JSON：`{"project_id","name","path","canvases":[{"canvas_id","name","is_main"}]}` | 只读；列出项目的全部画布，`is_main` 对第一张（主）画布为 `true`，其余为 `false`；未知项目 `isError: true`。 |
| `create_canvas` | 必填 `project`（项目 id 或 canonical 目录路径）；可选 `name` | 格式化 JSON：`{"project_id","canvas_id","name"}` | 在已存在的（已批准）项目里新建一张空画布；**不改变**人的当前活动项目 / 画布。`name` 省略或空白时默认 `画布 N`（项目当前画布数 + 1）。同名画布允许（解析时用 id 消歧）。成功后 `notify()`，新画布在左侧面板显示更新圆点。 |

### 目标解析规则（`project` / `canvas` 可选参数）

前 6 个工具（`get_canvas_state`、`get_selected_context`、`apply_flowchart_patch`、`apply_sequence_patch`、`mark_ambiguity`、`export_mermaid`）的 `inputSchema` 都有两个可选字符串属性：`project` 与 `canvas`（省略、`null` 或空白字符串均视为未提供；非字符串类型返回 `isError: true`，文本 `Invalid 'project': expected a string` / `Invalid 'canvas': expected a string`）。解析顺序与规则由 `Workspace::resolve_target(project, canvas)` 实现：

1. **两个都省略** → 使用 UI 当前活动项目 + 活动画布。若工作区没有任何活动画布，返回固定错误 `No active canvas: create or select a project first.`。
2. **只给 `project`** → 目标为该项目的第一张画布（主画布），**与 UI 当前活动画布无关**，确定性寻址。`project` 可写项目 id，也可写原始或 canonical 目录路径（`find_project` 先比 id，再比原始路径，再做 canonical 路径匹配）。
3. **`project` + `canvas`** → 在项目内先按画布 id 匹配，再按画布名匹配；同名画布多于一张时报错 `画布名称不唯一，请使用画布 ID`。优先使用 `canvas_id`。
4. **只给 `canvas`** → 先在所有项目中按画布 id 全局匹配（id 全局唯一），否则按画布名全局匹配；只有恰好一张同名画布时成功，跨项目重名报错 `画布名称不唯一，请使用画布 ID`。

其他解析错误文本：`项目不存在`、`画布不存在`、`项目没有画布`、`当前没有活动项目`、`当前没有活动画布`。这些错误都以 `result.isError: true` 返回，不影响其他画布；写入只落在解析出的目标画布上，重绘通知也只在目标画布实际变化时触发。

### 新工具响应细节

- `request_add_project`：
  - 参数校验：`path` 缺失 → `Missing required string argument 'path'`；非字符串 → `Invalid 'path': expected a string`；空白 → `Invalid 'path': must not be empty`；目录不存在 / 无法访问 → `项目目录不存在或无法访问`；路径不是目录 → `项目路径不是目录`（均为 `isError: true`）。
  - `name` 省略或空白时默认取目录名（canonical 路径的末段）；`requester` 去空白后写入待审批请求，供左侧面板显示 `来源: <requester>`。
  - 待审批模式：返回 `{"status":"pending","request_id":"req_…","name":"…"}`，请求出现在左侧面板顶部“待审批申请 (N)”区块（项目名、`来源: <requester>`、路径、`同意` / `拒绝` 按钮）。同一 canonical 路径重复调用返回同一个 `request_id`，不新增请求，也不触发重绘。人点“同意”后创建项目 + 主画布并自动切换过去；此后再次调用返回 `{"status":"existing","project_id":"…","canvas_id":"…","name":"…"}` 且不触发重绘。点“拒绝”移除该请求，之后可再次申请。
  - 直接创建模式：立即创建项目 + 主画布（`path` 必须存在且为目录，仍按 canonical 路径去重），自动切换到新项目的主画布，返回 `{"status":"created","project_id":"…","canvas_id":"…","name":"…"}` 并触发重绘。
- `list_canvases`：缺 `project` 或非字符串 → 工具错误；`project` 为未知项目 → `项目不存在`。`path` 字段是项目登记的 canonical 目录路径。
- `create_canvas`：缺 `project` → 工具错误；未知项目 → `项目不存在`；`name` 缺省或空白时服务端替换为 `画布 N`（项目当前画布数 + 1）。创建成功后不调用 `set_active`，UI 的活动画布保持不变；新画布由 MCP 创建，因不在 `saved_canvases` 中且不是活动画布，UI 会将其标记为未读（左侧显示 “●” 更新圆点）。

### `apply_flowchart_patch` 字段细节

- `add_nodes` / `update_nodes` 的节点字段：`id`（字符串，可选；新增时省略会自动生成）、`kind`（`Goal` / `Logic` / `Decision` / `Impact` / `Task` / `Constraint`；新增时必填，否则产生 warning）、`label`、`pos`（`[x, y]` 两元素数组）、`code_ref`、`ambiguity`、`resolution`、`status`（`Pending` / `Running` / `Done` / `Failed`）。`update_nodes` 必须提供 `id`。
- `add_edges` / `update_edges` 的边字段：`id`、`from`、`to`、`label`、`is_error_path`（bool）、`is_dangling`（bool）。`add_edges` 必须提供 `from` 和 `to`；非 dangling 边引用不存在的节点会产生 warning。
- `remove_nodes` / `remove_edges` 为 id 字符串数组。

### `apply_sequence_patch` 字段细节

- 参与者字段（`add_participants` / `update_participants`）：`id`、`label`、`kind`（`Client` / `Service` / `Database` / `External`）、`code_ref`。`update_participants` 必须提供 `id`。
- 步骤字段（`add_steps` / `update_steps`）：`id`、`from`、`to`、`label`、`mode`（`Sync` / `Async`）、`contract`（`{request, response, errors:[{code, desc}]}`）、`group`（`{id, kind: Alt|Loop|Opt, condition}`）、`ambiguity`、`resolution`。`add_steps` 必须提供 `from` 与 `to` 且引用已存在的参与者；`update_steps` 必须提供 `id`。
- `move_step`：`{ "id": "<step id>", "index": <0 起始整数> }`。
- `remove_participants` / `remove_steps` 为 id 字符串数组；删除仍被步骤引用的参与者会给出 warning。

## 设置中心与审批模式

顶栏“设置”按钮打开居中的“设置中心”窗口（`collapsible(false)`、`resizable(false)`）：

- **Agent 申请新项目**：两个可选按钮 `待审批`（默认，`agent_project_mode = "approval"`）与 `直接创建`（`"direct"`），下方显示当前模式说明。切换后立即写回 `workspace.json`（通过工作区索引的原子保存），窗口保持打开。
  - 待审批：“Agent 调用 request_add_project 后，在左侧项目栏生成待审批申请，人点同意后才创建项目与主画布。”
  - 直接创建：“Agent 调用 request_add_project 时立即创建项目与主画布，并自动切换过去（仍按目录路径去重）。”
- **只读信息**：工作区数据目录、工作区索引文件（`workspace.json` 路径）、MCP 端点（与顶栏 tooltip 相同：Unix socket、HTTP `http://<addr>/mcp`、9 个工具名），以只读多行文本框显示。
- 底部 `关闭` 按钮。设置窗口与文件对话框互斥：顶栏点“设置”会关闭当前对话框。

左侧项目栏顶部的待审批区块在 `pending_requests` 非空时出现：标题 `待审批申请 (N)`，每条申请显示项目名、可选 `来源: <requester>`、路径（悬停显示完整路径）、`同意`（primary 填充）与 `拒绝` 按钮。同意成功后展开新项目、清空检视面板草稿并立即落盘；状态栏显示 `已保存` 或 `审批失败: <err>` / `拒绝失败: <err>`。

## 客户端接入配置

> 所有接入方式都要求桌面 app 正在运行（MCP server 由 app 托管）；顶栏应显示绿色的 `● MCP 已连接`。若 HTTP 端口发生回退，请把下文的 `47653` 替换为 tooltip / 设置中心里显示的实际端口。

### Claude Code

项目根目录 `.mcp.json`（stdio 桥，推荐）：

```json
{
  "mcpServers": {
    "agent-whiteboard": {
      "command": "/persistent/home/alan/development/projects/agent_white_board/target/debug/agent-whiteboard-mcp",
      "args": []
    }
  }
}
```

HTTP 方式（需要 Claude Code 支持 HTTP transport）：

```bash
claude mcp add --transport http agent-whiteboard http://127.0.0.1:47653/mcp
```

或在 `.mcp.json` 中使用 HTTP 条目：

```json
{
  "mcpServers": {
    "agent-whiteboard": {
      "type": "http",
      "url": "http://127.0.0.1:47653/mcp"
    }
  }
}
```

### OpenCode

`opencode.json`（local，经 stdio 桥）：

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "agent-whiteboard": {
      "type": "local",
      "command": ["/persistent/home/alan/development/projects/agent_white_board/target/debug/agent-whiteboard-mcp"],
      "enabled": true
    }
  }
}
```

远程 HTTP 变体：

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "agent-whiteboard": {
      "type": "remote",
      "url": "http://127.0.0.1:47653/mcp",
      "enabled": true
    }
  }
}
```

## 典型闭环示例（stdio 桥或 HTTP `POST /mcp`）

流程：`initialize` → `tools/call request_add_project`（待审批）→ 人在左侧面板点“同意” → 再次 `request_add_project` 得到 `existing` → `list_canvases` → `create_canvas` → 带 `project` / `canvas` 的 `apply_flowchart_patch`（此时 UI 活动画布在别的项目上）→ `mark_ambiguity` → 人在 UI 确认决策 → 带目标的 `get_selected_context` → `export_mermaid`。

以下示例针对默认 HTTP 地址 `http://127.0.0.1:47653/mcp`。stdio 桥模式只需把同样的 JSON-RPC 行写到 `agent-whiteboard-mcp` 的 stdin，并从 stdout 读取响应行：

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"ping"}' \
  | AGENT_WHITEBOARD_SOCKET=/tmp/agent-whiteboard.sock \
    /persistent/home/alan/development/projects/agent_white_board/target/debug/agent-whiteboard-mcp
# {"id":1,"jsonrpc":"2.0","result":{}}
```

HTTP 调用通用形式：

```bash
curl -sS -H 'content-type: application/json' -d '<JSON-RPC 请求>' \
  http://127.0.0.1:47653/mcp
```

### 1. `initialize`

请求：

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"demo","version":"0.1.0"}}}
```

响应：

```json
{"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{}},"protocolVersion":"2025-06-18","serverInfo":{"name":"agent-whiteboard","version":"0.1.0"}}}
```

（握手后客户端通常会发送通知 `{"jsonrpc":"2.0","method":"notifications/initialized"}`，server 不返回响应。）

### 2. `request_add_project`：申请登记 Agent 的当前项目

请求（设置中心处于默认的“待审批”模式）：

```json
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"request_add_project","arguments":{"path":"/home/alan/work/my-service","name":"我的服务","requester":"claude-code"}}}
```

响应（`result.content[0].text` 解码后）：

```json
{
  "status": "pending",
  "request_id": "req_1735550000000000000_0",
  "name": "我的服务"
}
```

左侧面板顶部出现 `待审批申请 (1)` 区块，显示项目名、`来源: claude-code`、canonical 路径以及 `同意` / `拒绝`。重复调用同一路径返回相同的 `request_id`，不新增请求。

### 3. 人点“同意” → 再次 `request_add_project` 得到 `existing`

人在 UI 点“同意”后，项目“我的服务”创建成功（含主画布），并自动切换为当前活动项目 / 画布。Agent 再次调用：

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"request_add_project","arguments":{"path":"/home/alan/work/my-service"}}}
```

响应：

```json
{
  "status": "existing",
  "project_id": "p_1735550001000000000_1",
  "canvas_id": "c_1735550001000000000_2",
  "name": "我的服务"
}
```

（若设置中心切到“直接创建”，第 2 步会直接返回 `status: "created"` 以及 `project_id` / `canvas_id` / `name`，项目与主画布立刻创建并激活。`project_id` 与 `canvas_id` 形如 `p_<纳秒>_<序号>` / `c_<纳秒>_<序号>`。）

### 4. `list_canvases`：查看项目画布

```json
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_canvases","arguments":{"project":"p_1735550001000000000_1"}}}
```

响应（`project` 也可写 canonical 目录路径）：

```json
{
  "project_id": "p_1735550001000000000_1",
  "name": "我的服务",
  "path": "/home/alan/work/my-service",
  "canvases": [
    { "canvas_id": "c_1735550001000000000_2", "name": "主画布", "is_main": true }
  ]
}
```

### 5. `create_canvas`：在项目里新建一张设计画布

```json
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"create_canvas","arguments":{"project":"p_1735550001000000000_1","name":"设计稿"}}}
```

响应：

```json
{
  "project_id": "p_1735550001000000000_1",
  "canvas_id": "c_1735550002000000000_3",
  "name": "设计稿"
}
```

`create_canvas` 不改变人的当前活动画布；新画布“设计稿”在左侧面板带 “●” 更新提示，直到人点开它。省略 `name` 时默认命名为 `画布 N`（当前画布数 + 1）。

### 6. 带 `project` / `canvas` 的 `apply_flowchart_patch`：定向写入非活动画布

假设此时 UI 的活动画布仍是“默认项目 / 主画布”，Agent 直接对“我的服务 / 设计稿”写入：

```json
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"apply_flowchart_patch","arguments":{"project":"p_1735550001000000000_1","canvas":"c_1735550002000000000_3","add_nodes":[{"id":"n_target","kind":"Task","label":"目标画布节点"}]}}}
```

响应（`result.content[0].text` 解码后）：

```json
{
  "added_nodes": ["n_target"],
  "updated_nodes": [],
  "removed_nodes": [],
  "added_edges": [],
  "updated_edges": [],
  "removed_edges": [],
  "cascade_removed_edges": [],
  "auto_placed": [
    { "id": "n_target", "pos": [20.0, 20.0] }
  ],
  "warnings": []
}
```

写入只落在“设计稿”，当前活动画布不受影响；因为“设计稿”不是活动画布，左侧画布行与项目行会出现 “●” 圆点。

- `{"project":"p_…"}`（只给项目）永远定向该项目的**第一张画布（主画布）**，与 UI 当前活动画布无关；要在主画布加节点就传 `project` 而不传 `canvas`（或传主画布的 id）。
- `{"canvas":"c_…"}`（只给画布）按全局唯一的画布 id 解析，也可在名字全局唯一时按名字解析；跨项目或同项目重名会报错 `画布名称不唯一，请使用画布 ID`。
- `{}`（两者都省略）才作用于 UI 当前活动画布。

### 7. `mark_ambiguity`：在目标画布标记待确认问题

```json
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"mark_ambiguity","arguments":{"project":"p_1735550001000000000_1","canvas":"c_1735550002000000000_3","target":"node","id":"n_target","question":"这个新节点的边界条件是否明确？"}}}
```

响应（原始 HTTP body）：

```json
{"id":7,"jsonrpc":"2.0","result":{"content":[{"text":"{\"id\":\"n_target\",\"ok\":true,\"target\":\"node\"}","type":"text"}],"isError":false}}
```

`n_target` 在“设计稿”画布中变红并显示“待确认”；当前活动画布上的其他节点不受影响。

### 8. 人在 UI 确认决策

在左侧点开“我的服务 / 设计稿”，选中 `n_target`，右侧检视面板出现“歧义 · Agent 提问”区块：在“你的决策 resolution”输入框中填写决策（例如 `边界条件已明确`），点击“确认决策”。节点变为“已消解”，自动保存写入 `projects/<project_id>/<canvas_id>.json`。

### 9. 带目标的 `get_selected_context`：读取人类确认后的上下文

请求（目标画布上 `n_target` 仍处于选中状态）：

```json
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"get_selected_context","arguments":{"project":"p_1735550001000000000_1","canvas":"c_1735550002000000000_3"}}}
```

响应（`result.content[0].text` 解码后的内容）：

```json
{
  "selection": {
    "nodes": ["n_target"],
    "edges": [],
    "steps": []
  },
  "flowchart": {
    "nodes": [
      {
        "id": "n_target",
        "kind": "Task",
        "label": "目标画布节点",
        "pos": [20.0, 20.0],
        "ambiguity": "这个新节点的边界条件是否明确？",
        "resolution": "边界条件已明确"
      }
    ],
    "edges": [],
    "constraints": [],
    "resolved_decisions": [
      {
        "target": "node",
        "id": "n_target",
        "ambiguity": "这个新节点的边界条件是否明确？",
        "resolution": "边界条件已明确"
      }
    ],
    "unresolved_decisions": []
  },
  "sequence": {
    "participants": [],
    "steps": [],
    "resolved_decisions": [],
    "unresolved_decisions": []
  }
}
```

### 10. 带目标的 `export_mermaid`：导出目标画布

```json
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"export_mermaid","arguments":{"project":"p_1735550001000000000_1","canvas":"c_1735550002000000000_3","diagram":"flowchart"}}}
```

响应（`result.content[0].text` 摘录）：

```text
flowchart TD
n_target["目标画布节点"]
...
classDef pending fill:#3a1a1d,stroke:#f87171,color:#e8ebf2
classDef resolved fill:#173225,stroke:#4ade80,color:#e8ebf2
class n_target resolved
```

## 故障排查

- **app 未启动 / stdio 桥立即退出**：桥会在 stderr 打印 `agent-whiteboard-mcp: cannot connect to the Agent Whiteboard app at <socket>: <err>. Start the app first (it hosts the bridge).` 并退出码 1。先启动桌面 app（`cargo run -p desktop-ui` 或直接运行已构建的 `target/debug/agent-whiteboard`），确认顶栏为绿色 `● MCP 已连接`。
- **socket 不存在 / 连不上**：确认 app 与客户端（或 stdio 桥）使用相同的 `AGENT_WHITEBOARD_SOCKET`；未设置时检查 `echo "${XDG_RUNTIME_DIR:-/tmp}/agent-whiteboard.sock"`。正常应为 `srw-------` 的 socket 文件。app 被异常杀死后可能留下陈旧 socket 文件，重新启动 app 会先删除旧文件再绑定；若同时运行了另一个 app 实例，同路径 socket 会被新实例抢占，请为每个实例使用独立的 `AGENT_WHITEBOARD_SOCKET` 与 `AGENT_WHITEBOARD_HTTP_PORT`。
- **端口占用 / HTTP 连不上或 404**：默认端口 `47653` 被占用时，app 会静默回退到临时端口；把鼠标悬停在顶栏 MCP 状态上查看 tooltip 中的 `HTTP: http://<addr>/mcp` 行，或在设置中心“只读信息 → MCP 端点”中查看，或显式设置 `AGENT_WHITEBOARD_HTTP_PORT=47655` 后重启 app。HTTP 路径必须是 `/mcp`（`GET /health` 返回 `ok`，其他路径返回 404）。若客户端配置写死 `47653` 而 app 已回退端口，需要改用实际端口或固定 `AGENT_WHITEBOARD_HTTP_PORT`。
- **顶栏显示红色 `● MCP 未启动`**：悬停查看错误文本（例如 socket 路径无法删除 / 父目录不可写 / HTTP 绑定失败 / 启动超时）。检查 socket 路径权限与父目录，处理后重启 app。
- **`request_add_project` 一直返回 `pending`**：当前设置中心处于“待审批”模式，需要人打开左侧面板顶部“待审批申请 (N)”区块点“同意”；或打开设置中心切到“直接创建”（之后新的申请会立即创建，已存在的待审批请求仍保留，需先同意 / 拒绝）。重复申请同一路径不会产生新请求，返回的是同一个 `request_id`。
- **`request_add_project` 报 `项目目录不存在或无法访问` / `项目路径不是目录` / `Invalid 'path'`**：`path` 必须是已存在目录的绝对路径（canonical 化后去重）；空字符串或缺 `path` 会返回相应工具错误。
- **`No active canvas: create or select a project first.`**：工作区为空或 `active_project` / `active_canvas` 无效且调用未带 `project` / `canvas`。先在 UI 里新建 / 选择项目，或显式传 `project`（项目不存在则返回 `项目不存在`）；也可以先在 UI 用“+ 新建项目”或批准一个项目。
- **`项目不存在` / `画布不存在` / `画布名称不唯一，请使用画布 ID`**：`project` 只能是项目 id 或项目登记的 canonical 目录路径（原始路径里带 `./` 等也能经 canonical 匹配）；`canvas` 优先写画布 id，重名画布必须用 id。用 `list_canvases`（传 `project`）可确认项目的 `canvas_id` 与 `is_main`。
- **写入落到了错误画布**：只给 `project` 永远指向该项目第一张画布（主画布），不是 UI 当前活动画布；两者都省略才用 UI 活动画布。要用非主画布请同时给 `project` + `canvas`（或全局唯一的 `canvas`）。
- **数据目录 / 旧 `canvas.json` 迁移**：数据目录由 `AGENT_WHITEBOARD_DATA_DIR` 覆盖，否则若设置了 `AGENT_WHITEBOARD_CANVAS` 则取 `<该路径>.workspace`，否则取平台配置目录下的 `agent-whiteboard/`。只有当 `<数据目录>/workspace.json` 不存在时才会一次性迁移遗留画布（`AGENT_WHITEBOARD_CANVAS` 或 `<数据目录>/canvas.json`）为默认项目“默认项目”/ 主画布“主画布”，旧文件保留不动；之后以 `workspace.json` 为准。若隔离 QA 实例意外读到了旧画布，检查是否残留了旧的 `workspace.json` 或没有设置 `AGENT_WHITEBOARD_DATA_DIR`。
- **重新构建后未生效**：stdio 桥在 `target/debug/agent-whiteboard-mcp`，修改代码后执行 `cargo build -p mcp-bridge`（或 `cargo build --workspace`）；重启桌面 app，并让 Claude Code / OpenCode 重新连接 MCP（刷新或新开会话）。
- **写入后 UI 没刷新或未保存**：MCP 写操作成功后应触发 repaint；若画布未变化检查工具响应 `warnings` 与 `isError`（例如 `add_nodes` 缺 `kind`、边引用不存在的节点都会被写入 `warnings`）。自动保存有 500ms 防抖，稍等片刻或手动点击“保存”。写入非活动画布不会自动切换视图，而是显示 “●” 更新圆点，点开对应画布即可查看。
