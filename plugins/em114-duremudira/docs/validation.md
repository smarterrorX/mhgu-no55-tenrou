# 天廊讨伐的本地验证

按 [README](../README.md) 的顺序构建同版 SDK、地图、怪物，再分别运行以下测试。ARM 回放需要用户提供 GU 1.4 的 main.elf、平台资源和 Unicorn。素材、存档、NRO、图片和日志不进 Git。

|测试|检查范围|
|---|---|
|host.py、verify_atlas.py|末发丢包与重复、满血耐久抖动、交接帧同步扣款、跨一次硬直重置、怒态与回位交接、粒子句柄复用、贴图预算和动作资源一致性|
|verify_forge、verify_legacy|双线生产、两次强化、17 个已退役编号、V2 和 V3 回读、旧配装|
|verify_venom、verify_queue|属性直伤、原生抽选、入队时序、毒积蓄、既有异常与免疫|
|verify_fins、verify_profiles、verify_native_profiles|双手开合、旧新模型身份、装备回退与控制器边界|
|verify_erosion|GU 命中、实际防御率、重算、追伤排除、手部粒子、无音效和回收|
|verify_ai、verify_dispatch|原生 EMD 两组选择表，派生条件和逐帧事件|
|verify_quest、verify_encounter、verify_carve|三档任务、五猫与保险、门、楼梯、两栏报酬、本体剥取和原生回退|
|verify_launch、verify_timing、verify_geometry|三模式挑空与吼爆结算、延迟与寿命、激光扫掠|
|verify_status、verify_senses、verify_toxin、verify_zenith|毒与雷、技能免疫、阻挡、任务药剂回收、受击动作|
|verify_monster、verify_ranks、verify_rates、verify_balance|归档文件、原生参数、控怪端和副本的防御率、满血存活边界|
|verify_audio、verify_mix|本地音源与实录的比对，未经实录不能据此断言混音正确|

## 联机验收

1. 使用隔离的配置与存档副本，分别核对地图单装、缺少 m71、三种模式和原版任务。未接受任务时切换模式，入场后全队跟随控怪端。
2. 让不同武器的近战和远程分别命中头和四肢，并用本地时间标注切主前后两秒。对照队员与控怪端的部位、累计伤害、怪物 HP、有效动作序号和地图门。
3. 赢得讨伐后确认本体剥取四次。分别验证全员楼梯、缺人超时结算、飞行酒馆模型重载和再次出发。确认任务药剂不进入存档。
4. 回放、同机多进程和真实跨机各自记录。不得把断线模拟或调试击杀记为跨机自然讨伐通过。
