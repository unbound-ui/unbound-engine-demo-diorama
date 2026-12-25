# Unbound Diorama (`unbound-engine-demo-diorama`)

基于 **Unbound Engine** 构建的可玩 3D 箱庭解谜与平台跳跃桌面 Demo，支持通过 Unbound Engine Hub 一键拉取与 Windows 自动发版打包。

## 核心玩法与引擎特性

- **KCC 角色控制**：WASD / 方向键移动、`Space` 跳跃（含土狼时间与跳跃缓冲）、东侧 6 级石阶平滑攀爬。
- **物理推箱与压板机关**：推动 20kg 动态木箱至发光压板，触发北侧石质机关门缓缓升起开启。
- **往复移动平台**：确定性运动学往复平台承载角色横渡，配合东侧高台星光遗物收集。
- **NavMesh 巡逻 NPC**：离线烘焙庭院导航网格，驱动石像守卫绕中央石柱自动避障巡逻。
- **防穿墙跟随相机**：基于 `resolve_spring_arm_with_physics` 的球形扫掠防穿墙弹簧臂。
- **程序化 3D PBR 渲染与音效**：8 槽高对比度 PBR 材质与冷暖光照，程序化合成音效（无声卡/无头 CI 自动静默降级）。
- **纯 CPU 确定性内核**：零 `HashMap`/`HashSet`/`Instant::now`/`SystemTime`，配备完整纯 CPU 单元测试与双跑比特一致校验。

## 操作说明

| 按键 | 功能 |
| --- | --- |
| `WASD` / 方向键 | 移动与攀爬石阶 |
| `Space` | 跳跃 |
| `R` | 重置关卡 |
| `Esc` | 暂停 / 继续 |
| `Enter` | 开始游玩 / 通关重玩 |

## 本地运行与验证

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run --bin diorama-demo
```
