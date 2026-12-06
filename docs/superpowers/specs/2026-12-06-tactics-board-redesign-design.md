# 战术页重设计：球场成为主操作面（FM 式）

日期：2026-12-06
状态：已确认，待实现计划

## 背景与问题

当前战术页（`src/components/tactics/`）的操作体验不符合足球经理 / 实况足球类游戏的习惯：

- 球场（`TacticsPitch.tsx`）是**纯展示**组件，零交互，且只有 320px 宽，挤在表格右侧；窄屏时藏在按钮后面。
- 换人要"点名字选中 → 再点一个 → 弹对话框确认"三步，全程在表格里。
- 改槽位位置只能选下拉框，且限制在同一行内。
- 多数操作藏在行尾 ⋮ 上下文菜单里，可发现性差。
- 阵型切换是纯文本下拉框。
- 阵容改动即时写入、无撤销，拖错只能手动改回。
- 战术页没有"一键排出最佳首发"（该启发式只存在于赛前设置页）。

目标：把球场变成第一操作面，达到 FM / 实况式的战术操作体验。

## 已确认的决策

| 决策项 | 选择 |
|---|---|
| 交互模型 | 球场为主操作面（FM 式） |
| 布局 | 球场居中放大，右侧球员列表，左侧指令面板，大表格降级为数据视图 |
| 拖拽范围 | 全套：换人 / 改站位 / 拖替补上场 / 拖首发出场 |
| 点选行为 | 详情面板（右侧抽屉），移除旧换人对话框 |
| 阵型切换 | 可视化阵型选择器（迷你点位图） |
| 撤销 | 撤销栈（Ctrl+Z，约 20 步，前端重放） |
| 最佳首发 | 一键按钮，OVR×状态 + 位置适配度算法 |
| 数据视图 | 标签页切换（战术板 / 数据视图） |
| 详情面板 | 右侧抽屉 |
| 拖拽实现 | Pointer Events 自研（零依赖） |

## 后端约束（设计必须遵守）

- 槽位几何由阵型固定（`buildPitchRows(formation)`），`TacticsPitchSlot = {index, player, position, rowLabel, x, y}`。
- `set_slot_position(slot_index, position)` 只允许同行内改槽位的位置标签，不移动球员。
- 换人靠前端重算整个 `starting_xi_ids` 数组再整体 `set_starting_xi` 写入，没有"把 X 移到 Y 槽"的命令。
- 每次写入立即生效并同步到等待开球的比赛。
- 本设计**不新增、不修改任何 Tauri 命令**，全部复用现有后端能力。

## 第 1 节：架构与组件结构

### 新的组件树

```
TacticsTab（编排器，基本不变）
├── 写入错误横幅
├── TacticsCommandBar（保留；阵型 Select 换成新的可视化选择器）
├── 加载状态
├── TacticsWorkbench（重构）
│   ├── TacticsInstructionsPanel（左侧指令面板，不变）
│   └── 工作台区域（右侧，新增标签容器）
│       ├── [标签: 战术板] TacticsBoardView（新）
│       │   ├── TacticsPitch（改为可交互：拖拽 + 点选 + 落点区）
│       │   ├── TacticsBenchList（新，右侧替补/后备列表，可拖上场）
│       │   └── TacticsPlayerDetailDrawer（新，右侧详情抽屉）
│       └── [标签: 数据视图] TacticsPlayerTable（原样保留）
└── TacticsDialogs（只留预设选择；移除换人对话框）
```

### 新增文件

- `TacticsBoardView.tsx` — 战术板容器：球场 + 右侧列表 + 详情抽屉，持有拖拽状态。
- `TacticsBenchList.tsx` — 右侧球员列表（替补 + 后备），可拖拽到球场。
- `TacticsPlayerDetailDrawer.tsx` — 右侧抽屉：战术角色、比赛角色（队长/点球手等）、提拔/撤下、查看资料、属性一览。
- `TacticsFormationPicker.tsx` — 可视化阵型选择器（每个阵型画迷你点位图）。
- `useTacticsDrag.ts` — pointer 事件拖拽逻辑（幽灵、命中检测、落点判定）。
- `useTacticsUndo.ts` — 撤销栈（Ctrl+Z，约 20 步，前端重放旧状态）。
- `src/lib/autoPickStartingXi.ts` — 更聪明的最佳首发算法（OVR×状态 + familiarity 位置适配度）。

### 移除 / 改造

- `TacticsPlayerFocusPanel.tsx` — **移除**（被详情抽屉取代，属性对比 + 换人确认逻辑删除）。
- `TacticsDialogs.tsx` — 移除换人对话框，保留预设选择对话框。
- `TacticsLineupFrame.tsx` — **移除**（"表格+球场并排"布局被标签式战术板取代）。
- `TacticsLineupSection.tsx` — 重构为标签容器（战术板 / 数据视图）。
- `TacticsPitch.tsx` — 从纯展示改为可交互（加拖拽、点选、落点高亮）。
- `TacticsWorkbench.tsx` — 重构，托管标签式工作台区域。

### Hooks 调整

- `useTacticsLineup.ts` — 保留，但点选逻辑从"双人换人选择"改为"单人详情选择"。
- `useLineupSelection.ts` — 双人换人选择逻辑**移除**（拖拽取代），改为简单的 `selectedPlayerForDetail` 单选中状态。
- `useLineupWrites.ts` — 保留（所有写入仍走这里），每个写入外包一层撤销记录。

### 不变的部分

- 后端所有 Tauri 命令（`set_starting_xi`、`set_slot_position`、`set_formation`、`set_play_style` 等）。
- 指令面板、定位球、战术库（保存/加载/复制/重命名/删除）。
- 数据视图里的旧表格（含下拉框和 ⋮ 菜单，作键盘可达路径）。

## 第 2 节：拖拽机制（Pointer Events 自研）

### 拖拽源

- 球场上的球员 token（首发）。
- 右侧列表里的球员（替补 + 后备）。

### 点击 vs 拖拽的区分（关键）

- `pointerdown` 时不立即进入拖拽，先记录起点并 `setPointerCapture`。
- `pointermove` 位移超过 **4px 阈值**才进入拖拽模式——这样"轻点"和"拖动"能分开。
- 未超阈值就 `pointerup` = **点击** → 选中球员，打开详情抽屉。
- 超过阈值 = **拖拽** → 渲染跟随光标的幽灵 token，原 token 变暗（opacity 50%）。

### 落点命中检测

- 拖拽中每帧把指针坐标与各槽位 drop 区（bounding box）、替补区 drop 区做命中测试。
- 命中的合法目标高亮（accent 色环）+ 预览 fit 色调（exact/adapted/out），让经理松手前就知道结果。
- 非法目标（如门将槽拖非门将）显示红环 / `cursor: not-allowed`。

### 四个落点操作

| 拖拽源 | 落点 | 操作 | 后端写入 |
|---|---|---|---|
| 首发 | 另一首发占用的槽位 | 换人（两人交换槽位） | `set_starting_xi`（重写数组） |
| 首发 | 空槽位 | 移动（原槽变空） | `set_starting_xi` |
| 替补/后备 | 任意槽位 | 顶替（被顶者回替补） | `set_starting_xi` |
| 首发 | 右侧替补区 | 撤下 | `set_starting_xi` |
| 任意 | 球场外 | 取消（token 归位） | 无写入 |

### 合法性规则

- 门将槽只接受门将；受伤/停赛球员不能上场（`isMatchDayEligible`）。
- 拖到自己原槽 = 无操作。
- 所有合法性最终由后端校验，前端只做预览和禁用提示。

### 关于"改站位"（set_slot_position）的说明

拖拽球员到另一个槽位，球员就扮演那个槽位的位置（FM 式操作，覆盖换人/改站位/拖替补上场/拖首发出场）。但本应用还有一个独立操作 `set_slot_position`——**改变槽位本身的位置标签**（如把中场某槽从 CM 改成 DM），不移动任何球员。这个操作不是"拖球员"，而是"改这个槽是什么"，所以在**选中的槽位上放一个小控件**（详情抽屉里也提供）来改它，和表格里的 `SlotPositionSelect` 同源。拖拽模型保持干净：拖拽 = 移动球员，槽位标签 = 独立控件。

### 无障碍

- 拖拽是 pointer 驱动（鼠标/触摸）。键盘用户走数据视图的表格菜单（提拔/撤下/最佳位置/角色，已有路径）。
- 拖拽结果用 `aria-live` 播报（如"已交换 X 和 Y"）。

### 滚动处理

- 球场不滚动（自适应高度）。右侧列表拖拽靠近边缘时自动滚动（二期可选）。

## 第 3 节：布局、数据流、撤销、一键最佳首发

### 战术板布局（TacticsBoardView）

- 工作台区域顶部：标签栏（战术板 / 数据视图）。
- 战术板标签内：
  - **球场居中放大**：从 320px 放大到充满可用高度（高度驱动，宽度按 8:10 比例推导），是绝对主角。
  - **右侧替补列表**（TacticsBenchList，约 16rem 窄列）：替补 + 后备，可拖拽上场。
  - **详情抽屉**（TacticsPlayerDetailDrawer）：从右侧滑入，覆盖替补列表，带关闭按钮。
- 数据视图标签：旧表格原样，可滚动。
- 窄屏（< 60rem）：球场与列表上下堆叠，列表折叠为可展开区。

### 数据流

- `useTacticsLineup` 继续提供 `pitchSlots`、`bench`、`startingXI` 和写入处理器。
- 新增：详情抽屉的单选中状态 `selectedPlayerForDetail`（取代原双人换人选择）。
- 拖拽状态在 `TacticsBoardView` 里（经 `useTacticsDrag`）：被拖球员、幽灵坐标、悬停落点。
- 松手落点 → 调 `useLineupWrites` 的对应写入（`persistStartingXI` / `handleSlotPositionChange`），**写入前先记撤销快照**。
- 写入 → Tauri 服务 → 后端 → `onGameUpdate` 更新 store → 球场重渲染。

### 撤销栈（useTacticsUndo）

- 快照结构：`{ startingXiIds, formation, slotPositions[] }`。
- 每次阵容写入（换人/阵型/槽位位置）前，把当前快照压栈，栈深 20。
- Ctrl+Z / 撤销按钮（按钮放在命令栏 Save 旁，图标 + 翻译标签）：弹出快照并重放——阵型不同则 `set_formation`，各槽位位置不同则逐个 `set_slot_position`，首发数组不同则 `set_starting_xi`。栈空时按钮禁用。
- 重放期间用 busy 标志锁住输入，防止交错；新游戏/加载战术时清空栈。
- 不做重做（YAGNI）。

### 一键最佳首发（autoPickStartingXi）

- 按钮作为球场左上角的覆盖层小工具条："一键排出最佳首发"（紧贴球场，不占命令栏）。
- 纯函数算法（可单测）：按位置线，候选人排序键 = `OVR × (状态/100) × 适配系数`，适配系数来自 familiarity（natural=1.0 / adapted=0.9 / out=0.7，精确值），每线取前 N 名（N=该线槽位数），剩余槽位用剩余最高分补齐。
- 返回新 `startingXiIds`，经 `persistStartingXI` 写入（带撤销快照）。
- 比赛前页启发式多了位置适配度这一项。

### 可视化阵型选择器（TacticsFormationPicker）

- 替换命令栏的文本 Select。
- 弹层里列出 `FORMATIONS`，每项画一个迷你球场点位图（复用 `buildPitchRows` 几何，缩小渲染）+ 阵型字符串。
- 点击 → `handleFormationChange`（带撤销快照）。

## 第 4 节：错误处理与测试策略

### 错误处理

- 所有写入仍走 `useLineupWrites`，失败经 `onWriteError` 在页顶显示翻译后的错误横幅（现有机制不变）。
- **撤销快照只在写入成功后压栈**——避免记下从未生效的状态；写入失败则快照丢弃，阵容从 store 原样重渲染（自动回退）。
- 非法落点（门将槽拖非门将、受伤球员上场）：前端直接禁止 drop（显示非法目标），不发起写入；后端校验兜底。
- 撤销重放失败：显示错误并停止重放，日志记录；栈保持可用。
- busy 期间（写入中 / 撤销重放中）锁定拖拽和控件，复用现有 `isTacticWriteOut` 模式。
- 陈旧响应：沿用现有 `runAfterApplies` / `setupKey` 模式。

### 测试策略（TDD，前端为主）

后端零改动（全部复用现有 Tauri 命令），所以**无新 Rust 测试**。前端新增/改造：

| 测试文件 | 覆盖 |
|---|---|
| `useTacticsDrag.test.ts` | 拖拽状态机：点击/拖拽阈值、落点命中、四个操作、非法落点 |
| `useTacticsUndo.test.ts` | 压栈/弹出、重放顺序、栈深 20、加载时清空 |
| `autoPickStartingXi.test.ts` | 算法：适配系数、按线填充、边界（合格球员<11、全门将等） |
| `TacticsPitch.test.tsx` | 交互：pointer 序列触发正确操作、点击开详情抽屉、落点高亮 |
| `TacticsBoardView.test.tsx` | 布局、标签切换、拖拽集成 |
| `TacticsBenchList.test.tsx` | 可拖拽项、拖到球场 |
| `TacticsPlayerDetailDrawer.test.tsx` | 角色选择、比赛角色、提拔/撤下、资料链接 |
| `TacticsFormationPicker.test.tsx` | 渲染阵型点位图、选择触发 `handleFormationChange` |

### 需改造的现有测试

- `TacticsTab.pitch.test.tsx` — 球场变可交互，更新断言。
- `TacticsTab.lineupRequests.test.tsx` — 换人对话框移除，改为拖拽操作断言。
- `TacticsTab.slotPosition*.test.tsx` — 控件移位但处理器不变，适配。
- `TacticsPlayerFocusPanel.test.tsx`、`TacticsLineupFrame.test.tsx` — 随组件删除。
- `useLineupSelection.test.ts` — 双人选择移除，改为单选中测试。

### i18n

- 所有新字符串（标签名、抽屉标签、一键最佳首发、撤销、拖拽播报）加入全部 `SUPPORTED_LANGUAGES`，`localeCoverage.test.ts` 强制。

### 架构与无障碍

- `src/architecture.test.ts`：新组件不违反分层（lib/utils/services/store 不导入组件，`invoke` 只在 services）。
- 详情抽屉用 `Dialog`（焦点陷阱、Esc 关闭）；拖拽结果 `aria-live` 播报。

## 范围外（YAGNI）

- 重做（redo）栈。
- 拖拽时列表自动滚动（二期可选）。
- 球员个人指令（如"贴紧盯人""拉边"）——后端无对应能力。
- 定位球战术板（拖拽摆定位球站位）——现有定位球是选人，不是摆位。
- 后端新增命令。
