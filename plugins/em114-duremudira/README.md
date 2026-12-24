# 极傲皇冰龙 No.55

本插件移植 MHF-Z 的「極み傲るドゥレムディラ」。到集会所下位 ★3 接「远古的天穹之塔」、上位 ★7 接「童话：永生的巫女与禁忌的门番」，或到猎人酒场 G ★4 接「轰鸣于忘却彼方的致死雷电」，从任务板左侧的出发点进入天廊。沿初始朝向直走，直接穿过大门。限时 50 分钟讨伐，击杀后经对面大门到楼梯，全员到齐加速结算。三档分别随原版 `10334`、`10701`、`11408` 解锁。三档契约金依次为 1,200、1,600、2,900 z。全队累计五次力尽失败，猫饭保险沿用 GU。结算提供两组共 24 种素材，本体基础剥取四次，另有 7 种素材。可在[天廊工房](docs/weapons.md)生产 17 个类别的 20 把武器，均可强化至 Lv.3。

| 内容 | 原作 | GU |
| --- | --- | --- |
| 物种 | PC `em167.pac`，高清版模型与纹理 | `em114_00`，物种 114 |
| 任务 | `23649` 讨伐，与 `23648` 击退区分 | `11010015` 下位 ★3、`11010016` 上位 ★7、`11010017` G ★4 |
| 场地 | 天廊入口 `st414`、战斗区 `st398` | [天廊 m71](../frontier-maps/docs/tenrou.md)，0 区单向进入 1 区 |
| 体力与肉质 | 小屋 `dolem_nt.htm` 个体 No.55「極傲」，30,000 | [战斗数据](docs/combat.md)，两份七部位肉质表一致，[模拟器体力倍率](docs/quest.md) |
| 攻击与全体防御率 | [任务倍率](docs/quest.md#攻防倍率) | 下位 6.10 / 0.68，上位 12.00 / 0.52，G 位 20.50 / 0.40 |
| 图标 | 167 无独立任务图，借用同族 132 的图 | `10167`，仅影响任务贴图 |

本机猎人首次入场并实际力尽、活着回到营地、再进战区时，通过剑王 SDK 将 GU 回避保护延长至至少 90 运行帧。只触发一次，不延长队友的保护，也不重置怪物动作。

## 构建与验收

`MHFZ_SDT` 指向本地解压的 `mhfsdt` 二进制表。从仓库根目录运行，按[构建说明](../../docs/build.md)准备 Forge、资源目录与本地 ELF。怪物的 `--vita` 默认为 `research/mhfz/eboot.bin.elf`，原生回放使用 `research/mhgu/main.elf` 和 Unicorn 2。雷番另从 PC 的 `sound/common01.snd` 读取第 35 号请求，见[毒雾声](docs/toxin.md#毒雾声)。生成资源留在各插件的 `dist` 与 `target`。

武器转换使用 Rust、NumPy 和本地爆速斧归档。将 `NO55_PYTHON` 设为装有 NumPy 的 Python 解释器，`NO55_XR_ARCHIVE` 指向已有的 `4-xr-weapons/romfs/nativeNX/arc/xr/accel_axe.arc`。雷番不分发控制器或共享 SDK。详见[工房构建、素材与联机验收](docs/weapons.md)。

```sh
python3 plugins/mhgu-sdk-runtime/package.py
python3 plugins/frontier-maps/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
python3 plugins/em114-duremudira/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
nx=plugins/em114-duremudira/dist/em114-duremudira/romfs/nativeNX
python3 plugins/em114-duremudira/tests/verify_quest.py "$MHGU_ROMFS" --native "$nx"
python3 plugins/em114-duremudira/tests/verify_monster.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_status.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_toxin.py "$MHFZ_SDT" "$nx"
python3 plugins/em114-duremudira/tests/verify_balance.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_ranks.py "$nx"
python3 plugins/em114-duremudira/tests/verify_rates.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_carve.py "$nx"
python3 plugins/em114-duremudira/tests/verify_encounter.py
python3 plugins/frontier-maps/tests/verify_tenrou.py --replay
```

单独测试启用 Forge、SDK、`plugins/frontier-maps/dist/frontier-maps` 和 `plugins/em114-duremudira/dist/em114-duremudira`。完整工房还需要霸种冥雷龙已登记的飞龙种素材以及三类扩展武器的控制器。合包时准备这些组件和基础包，打包器与验收脚本使用相同参数。

```sh
python3 tools/package_release.py --include-duremudira --include-frontier-maps --include-supremacy-doragyurosu --include-magnet-spike --include-tonfa --include-accel-axe
python3 tools/tests/verify_packed_release.py --include-duremudira --include-frontier-maps --include-supremacy-doragyurosu --include-magnet-spike --include-tonfa --include-accel-axe
```

怪物和任务归入 `2-frontier-monsters`，地图归入 `3-frontier-maps`。更新旧版时保留其他怪物，用同一份 `frontier_maps.nro` 注册古迹与天廊。不要同时加载整合版和独立试作版。

开发者可单独构建两个插件。天廊与古迹共用地图插件，环境音跟随地图。怪物、任务和专属战斗曲在怪物包中。原表与经典模式门外蓝箱为空，加强模式每位猎人最多领取六瓶特效药。试用版的升级和组队步骤见[玩家说明](PLAY.md)。

### 单独分发 11.3.0

[0.23.5 及旧版验收记录](docs/validation.md)

怪物与地图按上游路径分开构建，共用现有 SDK。下列命令生成含工房的怪物包和独立地图包。

基础整包自带 m70 时，用下列步骤生成两个可直接合并的文件夹。不要覆盖已安装的 SDK 或 `frontier_maps.nro`。先设置 `DUREMUDIRA_BLENDER` 为本机 Blender 可执行文件路径以重现高清包。未设置时保留普通转换器输出。仅构建期需要 Blender，见[曲面和 PNG 工程](docs/geometry.md#高清试玩包)。

```sh
python3 plugins/frontier-maps/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT" --tenrou-only
python3 plugins/em114-duremudira/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
python3 plugins/em114-duremudira/bundle.py target/no55
```

默认输出保留上游两目录结构，适用于合入已有的 `mods`。如需生成可直接合并到游戏根目录的独立包，给最后一条命令附加 `--quest-index "$NO55_INDEX_NRO"`。参数指向单独审查过的任务索引 NRO。打包器校验其 SHA-256 和怪物版本、姿势采样、任务及地图范围。重编索引时需重新做语言、载入与回城验证再更新摘要。该组件仅安装到 `mods/No55-QuestIndex`，不要把它重新编入怪物或重复装载。发行包不附带共享 SDK、其他作者的装备插件和武器表。

从 11.0.5 沿用的[姿势采样](src/pose.rs) 同时供构建器和运行时使用。改动它后需要重新构建怪物 ARC 和插件。两者连同场地按同一版本发布。封包工具检查选招记录和代表片段的 LMT 长度，拦截旧插件与新 ARC 或新插件与旧 ARC 混装。

## 三种选招模式

[经典](src/classic.rs)采用 10.2 对应维护源码中的选招、距离和远程分支。三种模式共用[动作与特效时点](src/timing.rs)、判定和地图。经典的异常、控制和任务规则与原表一致。文件包内没有旧版可执行插件。

在 GU 暂停菜单中打开 **选项 → 第 4 页第 4 行 → 极傲皇冰龙模式**。按 A 进入编辑，左右选择原表、加强或经典，A 确认，B 取消。无需额外菜单插件。每次启动默认经典，出发时锁定。进入任务后改动只影响下次出发。有效快照同时同步本局模式。创建怪物时的本地初始选择见日志 `[em114-ai]`。各模式共用解包表和基础目标评分。经典模式在空闲选招时额外处理正面持续输出与后方尾砸。全模式动作和决策时钟乘以 1.02，光束提前四个 60 Hz 游戏帧收判。加强在同类招式连续出现时从同一行改选，保留已开始的派生。仅在两段可转向前摇对已锁定的远程猎人追加 5% 转角，启用坏毒、个人补给、辿异吼震和一次 5% 血量连段。详见[选招说明](docs/ai.md#原表与加强版)。

## 行为与资源

[构建入口](assets/src/main.rs) 读取本地游戏资源，使用[高清本体与细分网格](docs/geometry.md)沿用高清版原始底色并按 GU 场景调整反光。眼光和电弧独立叠加。构建时生成 51 段完整骨架动作、63 行攻击记录、59 组判定、原生粒子条目和一条独立的[贴地阴影](src/shadow.rs)。按 [AI 说明](docs/ai.md) 可复查 EMD 435、436 的 576 个表位与原生分派。

- [控制端](src/actor/control.rs)按距离、相对方向、后方遮挡和怒态选招。首次进场朝向正门，按 11 → 120 → 147 播放入场、怒吼、放电和大范围攻击。低于 50% 和 20% 时各有一次独立的 147。待机 31，死亡 68。冲刺段结束时重新检查前方阻挡与目标距离。MOT 31 允许在下一个原作逻辑刻发起请求，两种模式均保留原表允许的重复。
- [战斗回调](src/actor/combat.rs) 合并 MOT 的声音、粒子和代码事件。18 段动作只读对应普通编号的 507 条直接特效，不叠加扩展编号。MOT 136 在第 240 个采样按 SDT 44 初始化顺序生成两道地面特效。[投射与地面效果](src/frost.rs) 按[动作采样表](src/frost/events.rs)处理喷射起止、紫雷、落石、爪部、地面传播和 36 个喷发点。[释放回调](src/units.rs) 跟踪本怪物发出的粒子，避免切换动作、死亡或切区后继续发射。
- 原始 47 行、1 行可转向喷射替代与 11 行补充体术统一加入[紫毒姬剧毒、雷伤和雷异常](docs/status.md)。加强模式对 24 行原始记录及其 1 行替代启用[高清版坏毒](docs/toxin.md)，另在加强吼震的有效接触上应用坏毒。SDT 3、6、9、11 和 36 缺少单独形状，只保留对应表现。202 映射为上挑，217 映射为水平吹飞。共用表提供 2 行无伤害控制和 2 行加强替代，按 GU 高级耳塞、耐震判断。命中时机、喷射扫角、粒子附着、光照和多段传播仍需逐帧对照。攻防与报酬见[任务说明](docs/quest.md)。
- [联机回调](src/actor/network.rs) 接入 GU 的 CheckedCodec 和原生状态发布。[封包与顺序校验](src/wire.rs) 和 [换主校验](src/handoff.rs) 可独立回放。字段布局、失败条件和复测命令见[联机协议](docs/network.md)。

[极傲的受击反应](src/reactions.rs)使用 No.55 的眩晕、部位和积怒表。保留头部眩晕与普通招式准备阶段的短硬直。大招与血量技不受破位短硬直打断。眩晕使用边境动作 102，计时结束后由 103 复起。多人请保持同一插件版本。

## 安装兼容

玩家使用 [11.3.0 安装及联机说明](PLAY.md)。以剑王 202612231731 整包为基线。旧 Adam-MHGU-拓展武器会覆盖穿龙棍、磁斩锤的控制器与清单，部分扩展字段超出本次运行时支持范围。新版 Adam 武器配套和新增武器合集另行验证。联机前检查两把试作型的等级、归档合并和多把大型武器并用时的资源占用。旧装备菜单与新版 EquipmentManager 分属不同接口。不要通过调换顺序、清空武器表或改写旧档跳过校验。旧版 Adam 事件情况另见[技能验证](docs/status.md#adam-事件兼容)。

## 游戏内复测

按[验收记录](docs/validation.md)检查三档任务、入口动作、伤害同步和楼梯结算。怪物和地图需一同更新。角色可以在怪物控制权仍属于自己的情况下力尽回营，场内目标和动作继续更新，营地不产生本怪物的攻击和特效。建房者退出仍会导致房间关闭。

## 联机要点

发任务者、建房者与怪物控制成员可能不同。控怪端离开战斗区后，唯一存活在场的猎人稳定 90 个运行帧且最近 60 帧没有血量、耐久或破坏标记变化时，尝试由 GU 把控制权交给这名猎人。每 6 帧同步方向和目标。活体 HP 每次降低后当帧申请原生 2 型包，其他密集状态变化可合并。末次变化后第 6、18 帧和每 90 帧重新读取现值发送。

GU 的 `0xCBA54` 把剩余耐久低 12 位与硬直次数装入同一字段，`0xCB22C` 解包时只还原低 12 位。插件保留原有高位修复。三档基础体力为 30,000，实际体力按模拟器倍率调整。七槽耐久都在 12 位范围内，可额外校验控怪端结算后的完整数值。只有换主首帧符合[交接条件](docs/network.md)时才继承旧主已结算的 HP 和耐久。在严格条件下，可将射手确认且旧主尚未结算的差额放回 GU 队列一次。晚到、混合支付、破位及引擎回退仍可能漏记。各端应使用同一版本并保留命中日志。

## 任务结束与特效回收

使用上游 #14 的 `particle::BankSource`。怪物转换器生成常量和 `EffectUnique` 资源槽。请用本分支重新生成 `target/assets/bindings.rs`，避免复用旧的静态粒子库。提交特效时，SDK 在取得原生句柄后归还本次查询的临时引用。原生活动粒子按各自的生命周期结束。雷番没有额外的常驻 PEL 缓存，也不会主动释放 SDK 或其他插件的资源。

对象销毁时先解除本体的地面阴影、子特效时钟和跟随单元。最后一个登记对象退出才记录 `[em114-return] bank=source`。其中 `stopped` 是本次要求停止的单元数，`tracked` 和 `pulses` 是本插件剩余记录数。两项归零只能确认这两张表已清空。回城后还要检查 GU 资源表和人物、武器、随从及场景的实际显示。

最后一个雷番退出时，在游戏线程归还本插件持有的两个怪物音效库和按需使用的坏毒音效库。日志 `srqr` 表示实际归还的缓存引用数，通常为 2，坏毒喷雾播放后可为 3。它不代表 GU 队列已播完或释放了多少槽位。再战时检查开场吼声、激光声与对应的 `[em114-sound]` 记录。声音事件日志不能单独证明玩家已听见。战斗曲由原生 BGM 服务管理。此处仅需重新构建内容插件，使用[音效库接口](../../crates/mhgu-sdk/docs/combat.md)无需替换共享运行时。

加强模式另预载一份猎人吼震动作。最后一只退出后在注册表锁外归还缓存。日志 `lmt=1` 表示已归还，`lmt=0` 表示没有持有缓存，经典和原表通常为 0。已绑定到猎人模型的引用由 GU 管理。第二局重新预载。只需重编怪物插件，既有共享运行时无需替换。

## 战斗开销

只在真正选招等需要方向时计算目标方位。单人保留血量和关键状态变化日志，减少重复打印，多人发包流程不变。静止时仅在原生地面探测与 GU 地面高度一致、未命中特殊表面时复用结果，最多连续三帧。影子位置和朝向每帧更新。移动、高度改变、单位释放及换区后重新探测。
