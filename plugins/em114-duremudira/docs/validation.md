# 天廊讨伐的本地验证

按 [README](../README.md) 的顺序构建同版 SDK、地图、怪物，再分别运行以下测试。ARM 回放需要用户提供 GU 1.4 的 main.elf、平台资源和 Unicorn。素材、存档、NRO、图片和日志不进 Git。

|测试|检查范围|
|---|---|
|host.py、verify_atlas.py|末发丢包与重复、满血耐久抖动、交接帧同步扣款、跨一次硬直重置、怒态与回位交接、粒子句柄复用、贴图预算和动作资源一致性|
|verify_forge、verify_legacy|双线生产、两次强化、17 个已退役编号、V2 和 V3 回读、旧配装|
|verify_element_panels|原生详情页的两种元素、自定义毒行、旧路线和记录完整性|
|verify_showcase|工坊单件模型的摆放、旧号沿用、换装过渡、模型未到、旁观和狩猎挂点隔离|
|verify_model_windows|原始绘制、隐藏窗口、缩放边界、链表和外来模型|
|verify_geometry|静态与扫射光束、尾砸碎石半径、同组对照|
|verify_bow_payload、verify_ammunition|弓箭提取、蓄力、分箭和逐箭结算。两类弩使用原生弹种、内藏弹、速射或蹲射|
|verify_rarity、verify_element_panels|153 个武器等级的详情页、比较栏、稀有度及控制器覆盖。独立武器的旧 SDK 限制另列|
|verify_arrival、verify_status|入场高位保持、落地、交接保护和眩晕回环。引擎时钟与渲染复验分别记录|
|verify_gear_sources|武器模型、骨架与引用关系。需要本地归档|
|verify_venom、verify_queue|属性直伤、原生抽选、入队时序、毒积蓄、既有异常与免疫|
|verify_fins、verify_profiles、verify_native_profiles|双手开合、旧新模型身份、装备回退与控制器边界|
|verify_erosion|GU 命中、实际防御率、重算、追伤排除、手部粒子、无音效和回收|
|verify_ai、verify_dispatch|原生 EMD 两组选择表，派生条件和逐帧事件|
|verify_quest、verify_encounter、verify_carve|三档任务、五猫与保险、门、楼梯、两栏报酬、本体剥取和原生回退|
|verify_guard|三种模式下四条激光，防御强化、复合技能、防御性能、GP 和快速防御分支，同时记录接触与最终判定，另测猎猫 16.38 和非目标怪物|
|verify_launch、verify_timing、verify_geometry|三模式挑空与吼爆结算、延迟与寿命、激光扫掠|
|verify_status、verify_senses、verify_toxin、verify_zenith|毒与雷、技能免疫、阻挡、任务药剂回收、受击动作|
|verify_monster、verify_ranks、verify_rates、verify_balance|归档文件、原生参数、控怪端和副本的防御率、满血存活边界|
|verify_audio、verify_mix|本地音源与实录的比对，未经实录不能据此断言混音正确|

## 补充回放

在本插件目录，将 `NATIVE`、`SDK`、`NRO` 分别指向构建出的 nativeNX、SDK 插件与本插件。第三条可附加 `--equipment` 与实际 frontier_equipment.nro 路径。

```sh
python tests/verify_element_panels.py "$NATIVE" "$SDK" "$NRO"
python tests/verify_showcase.py "$NATIVE" "$SDK" "$NRO"
python tests/verify_model_windows.py "$NATIVE" "$SDK" "$NRO"
python tests/verify_geometry.py "$MHGU_ROMFS" "$NATIVE" --sdk "$SDK" --plugin "$NRO"
```

## 天廊单图与合编

地图合编时传入同时注册古迹 70 和天廊 74 的插件。独立发行时加 `--standalone`，再用 `--former` 指定仅有古迹的插件。每轮都先验证缺图时的解锁情况。独立版还逐个注册两图，交换地图顺序，并分别让 SDK 和内容先加载。三档雷番和原版对照任务都检查解锁前后。

```sh
python tests/verify_access.py "$NATIVE" "$SDK" "$COMBINED" --former "$M70"
python tests/verify_access.py "$NATIVE" "$SDK" "$M74" --standalone --former "$M70"
```

## 联机验收

1. 使用隔离的配置与存档副本，分别核对地图单装、缺少 m74、三种模式和原版任务。未接受任务时切换模式，入场后全队跟随控怪端。
2. 让不同武器的近战和远程分别命中头和四肢，并用本地时间标注切主前后两秒。对照队员与控怪端的部位、累计伤害、怪物 HP、有效动作序号和地图门。
3. 赢得讨伐后确认本体剥取四次。分别验证全员楼梯、缺人超时结算、飞行酒馆模型重载和再次出发。确认任务药剂不进入存档。
4. 回放、同机多进程和真实跨机各自记录。不得把断线模拟或调试击杀记为跨机自然讨伐通过。

### 持续射击跨越换主

从仓库根目录执行 `python plugins/em114-duremudira/tests/host.py`。按 [DHF5 交接规则](network.md#跨硬直阈值时的交接)验证两个并行的 32 帧时钟。射手从最后一次旧命中的首次观察开始等，接手者从本机接管或最后一次实际状态改变开始等。两端都不计首次观察前的步长。双弓合成用例以 29934 为共同体力，后续原生扣 22，最后一笔在接管后第 172 帧。若两个已等足的旧累计确认在第 188 帧收齐，本机还要等 16 帧。第 204 帧才能补第 5、6 槽各 2、3 点，最终体力 29907。

另查满血开场让权和战时第一击刚发生时离线。后者必须保留旧名单。轮换旧主、接手者和射手，覆盖七个部位。分别用真实项目回调与缺少回调的对照，核实一记旧箭与一记金额更大的新箭是否符合[分离条件](network.md#满血首击与同槽后继)。原始时序的模拟投递只能说明在输入凭据成立时如何结算，真实弹体、入队结果和原生采纳要逐端核实。

另测同槽先后两次各 7 点、不同席位同槽、快路径已付或被拒，以及签名先到而新箭第 33 帧才扣的反例。同槽来源不明时记录 `held`，复核其余独立槽，保留未补差额。还需把旧命中实扣放在最终确认前后分别验证。晚于补款才到达的原生旧报告无法由较早的累计预知，有重复风险。不得把这类场景记作已覆盖。

原有 180 帧上限对无扣血的等待仍生效。仅原生体力下降可以延后截止时间，最多增加四轮 12 帧确认及 32 帧稳定期，合计不超过 260 帧。重复报数、未取得全员确认、房间变动和二次掉线都不能授权额外伤害。双弓与近战各跑一轮，同步检查旧控怪端最后一次扣款、新端恢复队列、各端最终七部位耐久。以本地直接命中为基准，保留同机与真实跨机的独立记录。

## 弓箭在不同 SDK 上的复验

`verify_bow_payload.py` 对每支箭都记录 GU 原生接触和伤害请求，再核对被接受的数值、伤害事件、毒量与实际扣血。安装的 SDK 如果提供 `QueuedContactV1`，还会检查服务标识、订阅和单次回调。没有该服务的旧版走原生观察。声明了服务却没有注册、标识不符或订阅失败均中止测试。

使用同一盘游戏数据分别运行，按版本保存输出。每份结果应有 312 对抽选、164 条完整扇射和 6 个免疫对照。`queue_observer` 记录实际使用的观察方式。这组测试控制了接触几何，不能证明真实射击的瞄准或联机部位。

## 11.9.7 联动回归

独立天廊使用 74，任务号与角色通关位保持原值。`verify_access.py --standalone` 可另给 `--forest <本地大森林插件>`，对比只有 71、同时启用 71 和 74 及两种加载顺序。大森林单独加载时，天廊任务不能解锁。旧天廊和大森林有重名资源，先核对所有者，不能批量删除 m71 路径。

[激光地面波复核](ray.md)区分注册复用、渲染计数和游戏实际呈现。相同输入须保持全部攻击窗口、口部预警、地面波顺序和退场释放。一个 SDK 接口测试无法替代对局帧时。
