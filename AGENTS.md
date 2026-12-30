# AGENTS.md — Agent Whiteboard

本地桌面白板，把编码前的逻辑对齐从聊天搬出来：外部 Coding Agent 通过 MCP 申请登记当前项目目录、在项目下的画布上画流程图 / 时序图并标红 "待确认" 歧义，人在白板上切换项目与画布 review、填决策，确认后的画布或所选子图再由 MCP 读回作为编码约束。栈：Rust 1.99 workspace + egui/eframe 0.38（glow 渲染）+ tokio + JSON-RPC 2.0 MCP server。当前 98 个测试（canvas-ir 81、mcp-bridge 单元 12、transport 5），已托管于 GitHub：`tang5011235/agent-whiteboard`（private，默认分支 `main`）。

## 目录结构

```
Cargo.toml                  # workspace：三个成员、共享依赖、dev profile（debug=line-tables-only，依赖 opt-level=2）
crates/canvas-ir/           # 纯数据核心，零 UI 依赖
  src/workspace.rs          # Workspace / WorkspaceIndex / Project / CanvasMeta / ProjectRequest / Settings / AgentProjectMode；resolve_target、approve/reject、request_add_project、项目与画布 CRUD
  src/flowchart.rs          # FlowNode / FlowEdge / NodeKind / TaskStatus
  src/sequence.rs           # Participant / SequenceStep / Contract / StepGroup
  src/state.rs              # CanvasState { flowchart, sequence, selection }
  src/patch.rs              # apply_flowchart_patch / apply_sequence_patch + 自动布局
  src/context.rs            # selected_context：已解决 / 未解决决策
  src/persistence.rs        # WorkspacePaths（workspace.json / projects/<p>/<c>.json / exports/）原子读写、旧 canvas.json 迁移、default_data_dir
  src/mermaid.rs            # flowchart / sequence → Mermaid
  src/demo.rs               # 默认 demo 画布
crates/desktop-ui/          # egui 桌面应用，二进制 agent-whiteboard
  src/app.rs                # WhiteboardApp：顶栏、设置中心入口、双视图、左侧栏、工作区 + 每画布自动保存、更新圆点检测、启动 mcp-bridge
  src/project_panel.rs      # 可折叠左侧栏（project_panel / project_rail）：待审批申请、项目 / 画布树、未决徽标、更新圆点、行内 + / 改 / 删 按钮
  src/settings_center.rs    # 设置中心窗口：Agent 申请新项目（待审批 / 直接创建）+ 只读数据目录 / 索引 / MCP 端点
  src/flowchart_view.rs     # 流程图交互（拖拽/缩放/框选/右键增删/锚点连边/双击编辑）
  src/sequence_view.rs      # 时序图交互（步骤拖动排序、双击 Sync/Async）
  src/inspector.rs          # 右侧检视面板（属性编辑、resolution、确认决策）
  src/theme.rs              # ThemeMode（白天/黑夜/系统）+ DARK/LIGHT Palette
  src/dialogs.rs            # 打开/另存为/导出 Mermaid、新建/重命名项目与画布、移除确认（可选删除数据文件）对话框
  src/fonts.rs              # 启动时探测系统 CJK 字体
  src/viewport.rs           # pan/zoom 坐标换算
crates/mcp-bridge/          # MCP server 与传输，不依赖 egui
  src/server.rs             # McpServer：9 个工具（前 6 个支持 project/canvas 定向 + request_add_project / list_canvases / create_canvas）、JSON-RPC 路由
  src/transport.rs          # Unix socket 0600 + localhost HTTP + 启动握手
  src/bin/agent-whiteboard-mcp.rs  # stdio 桥（stdin 行 ↔ Unix socket 行）
  tests/transport_tests.rs  # 端到端传输测试
docs/architecture.md        # 分层、Workspace 数据模型、Mermaid 架构图/闭环图/时序图、关键机制
docs/mcp-integration.md     # 端点、环境变量、数据目录布局、9 工具字段细节、审批模式、客户端配置、排障
docs/screenshots/           # 各阶段验证截图
```

## 常用命令

```bash
cargo build --workspace
cargo test --workspace                  # 98 tests
cargo clippy --workspace --all-targets
cargo run -p desktop-ui                 # 启动桌面 app（Linux 下需 DISPLAY + XAUTHORITY）
cargo build -p mcp-bridge               # 产出 target/debug/agent-whiteboard-mcp
```

## 环境变量

| 变量 | 作用 |
| --- | --- |
| `AGENT_WHITEBOARD_DATA_DIR` | 工作区数据目录（覆盖平台配置目录默认值），内含 `workspace.json`、`projects/<project_id>/<canvas_id>.json`、`exports/`；隔离 QA 实例首选 |
| `AGENT_WHITEBOARD_CANVAS` | 遗留画布文件路径（兼容旧配置）。仅在没有 `workspace.json` 时作为首次迁移来源，迁移为默认项目“默认项目”/ 主画布“主画布”（旧文件保留不动）；未设置 `DATA_DIR` 时，数据目录取其值加 `.workspace` 后缀（`<canvas>.workspace`） |
| `AGENT_WHITEBOARD_SOCKET` | Unix socket 路径（app 与 stdio 桥都读），默认 `$XDG_RUNTIME_DIR/agent-whiteboard.sock` 或临时目录 |
| `AGENT_WHITEBOARD_HTTP_PORT` | HTTP 端口，默认 47653；被占用自动回退临时端口，实际地址在顶栏 MCP tooltip 与设置中心可见 |

## 必须守住的约定

- `canvas-ir` 不引入 egui / UI 依赖；`mcp-bridge` 不依赖 egui——只拿 `Arc<RwLock<Workspace>>` 和 `notify: Arc<dyn Fn() + Send + Sync>`（即 `ctx.request_repaint()`）。
- UI 与 MCP 共享同一个 `Workspace`（`WorkspaceIndex` + 每画布 `CanvasState`）。所有数据都写在数据目录内，**绝不在用户项目目录里创建文件**；项目只以 canonical 路径登记。
- 写工具（`apply_*_patch` 有实际变化、`mark_ambiguity` 成功、`create_canvas` 成功、`request_add_project` 新建 pending / 直接创建）才调用 `notify()`；`request_add_project` 返回 existing / 重复 pending 不通知；读工具只拿读锁。
- 寻址规则集中在 `Workspace::resolve_target(project, canvas)`：都省略 → UI 活动画布（无活动画布返回常量 `NO_ACTIVE_CANVAS` 原文）；只给 `project` → 该项目第一张画布（主画布），与 UI 活动画布无关；`project` 支持 id 或原始 / canonical 路径；`canvas` 先 id 后名字，同名报 `画布名称不唯一，请使用画布 ID`；只给 `canvas` 先全局 id 后全局唯一名字。
- `request_add_project` 按 canonical 路径幂等：已有项目 → `existing`；已有待审批路径 → 同一 `request_id` 的 `pending`；设置 `agent_project_mode`（默认 `Approval` / `Direct`）只影响新申请。`approve_request` 创建项目 + 主画布并 `set_active`。
- 自动布局只给新增 / 缺 pos / 与已有节点重叠的节点找空位，**绝不移动已有节点**。
- 补丁里的问题（缺字段、重复/未知 id、非法引用）记入 `warnings` 返回，不抛协议错误；工具级错误用 `result.isError: true`，JSON-RPC 协议错误才用 `-326xx`。
- 未决歧义判定唯一规则：`ambiguity.is_some() && resolution.is_none()`；`mark_ambiguity` 会清空已有 `resolution`。
- `CanvasState`、`WorkspaceIndex` / `Project` / `CanvasMeta` / `ProjectRequest` / `Settings` 及 patch 结构体所有字段加 `#[serde(default)]`，保证旧 JSON 可加载。
- 画布颜色一律用 `theme::bg()` 这类 getter；新增颜色同时加进 `DARK` 和 `LIGHT` 两个 `Palette`，视图里不要硬编码配色。
- `save_workspace_index` / `save_workspace_canvas` 保持原子写（写 `.tmp` 再 rename）；autosave 每帧比较索引与每张画布 JSON，差异持续 500ms 后落盘 —— 索引写 `workspace.json`，脏画布各写 `projects/<project_id>/<canvas_id>.json`。
- 每个项目至少保留一张画布；移除项目 / 画布默认只移列表，删除数据目录文件必须二次确认（armed）并校验路径分量。
- 更新圆点（`unread_canvases`）仅会话内状态：非活动画布的 JSON 与已保存快照不同（含 MCP 新建画布）即标记，成为活动画布或被移除时清除。
- 新增 MCP 工具时同步更新 `docs/mcp-integration.md`、`docs/architecture.md` 与顶栏 `mcp_endpoint_text` 工具列表；新增画布 / 工作区功能时在 `canvas-ir` 放纯函数并配单元测试。

## 踩过的坑（egui 0.38）

- `eframe::App` 的实现方法是 `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`，不是旧版的 `update(ctx, frame)`；面板用 `egui::Panel::top/right(...).show(ui, ...)`。
- 左侧栏展开与收起使用**不同 panel id**：展开是 `egui::Panel::left("project_panel")`（可调宽度 180..=340），收起是 `egui::Panel::left("project_rail")`（固定 40px）；共用一个 id 会导致状态串线 / 尺寸异常。
- egui painter 文本不随 viewport 自动缩放：放大视图时字号、线宽都要手动乘 `viewport.zoom`。
- 拖拽起点命中用 `ui.input(|i| i.pointer.press_origin())`，不要用 `interact_pointer_pos()`（快速拖动会漏判，落到画布平移上）。
- 流程图和时序图各有独立 `Viewport`（按画布 id 的 `flow_viewports` / `seq_viewports`），共用会导致一个视图平移后另一个被裁切；切换画布后视图状态互不影响。
- `Color32::from_rgba_unmultiplied` 不是 const fn，`Palette` 常量不能放 alpha 色；透明度在视图里按 active palette 现算。
- `allocate_ui_with_layout` 会把返回宽度收缩到子内容宽度，顶栏三列布局要在每列内 `ui.set_min_size(...)`。
- 选中且未决的歧义节点必须保留红色填充/边框和 "待确认" 徽标，只用 primary halo 表示选中，别被选中色盖掉。
- 居中窗口（设置中心、各类对话框）用 `egui::Window::new(...).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO)`；设置中心打开时通过 `dialog = None` 与文件对话框互斥。
- 左侧列表滚动区用固定 `id_salt("project_panel_scroll")`，避免切换项目 / 折叠时滚动状态错位。
- 更新圆点 / 未决徽标都占宽度，项目行与画布行计算 `name_width` 时要扣除对应控件宽度，否则名称按钮把按钮挤出可视区。

## 验证 GUI 改动

- 本机 X server 在 `DISPLAY=:0`，shell 默认没有 `DISPLAY`，启动和 `xdotool` 都要显式设置 `DISPLAY=:0 XAUTHORITY=/home/alan/.Xauthority`。
- 截图用 ImageMagick `import -window <id>`；窗口匹配用 `xdotool search --onlyvisible --name "^Agent Whiteboard$"` + `xdotool getwindowpid`，别只靠标题（可能有别的实例 / 预览窗口同名）。找到候选后还要用 `xdotool getwindowpid <id>` 与你自己启动的 PID（或 `_NET_WM_PID`）比对，确认是本次 QA 的窗口。
- 永远用独立环境变量启动隔离实例（如 `AGENT_WHITEBOARD_DATA_DIR=/tmp/aw-qa AGENT_WHITEBOARD_SOCKET=/tmp/aw-qa.sock AGENT_WHITEBOARD_HTTP_PORT=47658`），**不要杀用户正在用的 `agent-whiteboard` 实例**；结束只杀自己启动的 PID。
- 后台跑 GUI 用 `tool.bash({ run_in_background: true })`（不要用 eval cell 的 `Bun.spawn`，子进程会随 cell 死掉）。
- 没有 `Xvfb` / `scrot`；可用的交互/截图工具是 `xdotool`、`import`、`convert`、`ffmpeg`。
- 视觉坐标易看错：确认控件位置前先用 `convert img -crop 1xH+X+0 txt:-` 扫像素列定位，避免点空导致误判。
- 验证闭环时用真实 MCP 客户端（python 走 stdio 桥或 HTTP `POST /mcp`），覆盖 `initialize → tools/list（9 个工具）→ tools/call` 全流程；多项目验收可用审批 + 直接创建各走一遍，并在重启后用同一 `AGENT_WHITEBOARD_DATA_DIR` 验证持久化恢复。
