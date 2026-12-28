# 极傲皇冰龙 No.55

12.0.0-R14 与[天廊第二区番人](../em115-duremudira-district2/README.md)共用天廊和番人 SDK 1.1。本插件为两份内容提供入场保护、五次力尽、楼梯、蓝箱和本地异常结算。战斗主体、选招、怪物资源和结算表仍按物种分开。不要把旧版宿主与新版第二区混用。

11.9.9-R13 接入[番人 SDK](../../crates/tenrou-sdk/README.md)。三档由雷番施加的紫毒姬剧毒及其耐毒降级只保留原持续伤害的 30%。[来源与异常](docs/status.md)说明保留的原生条件和其他来源回退。番人自己的接口随怪物插件提供，继续使用剑王通用 SDK，无须替换运行时。

11.9.8-R12 更新[工房材料](docs/weapons.md)与[结算和剥取](docs/quest.md)。34 把新造和 17 把保留武器共用 136 条四槽配方，沿用通用 SDK 的装备与道具注册。包内不替换 SDK。需要先完成任务的顺序资格与铳枪 7–9 级仍在单独验证，当前按所持材料与武器等级交易。

11.9.7-R11 的 LTS1 发行版更新了[三档任务的名称、委托人和描述](docs/quest.md#任务文本与房主体力)。编号、解锁进度、接取条件和任务数值均不变。

11.9.7 将天廊迁至独立地图 m74，保留三个任务的编号和存档记录。首版地图原编号 m71 留给大森林。只在任务内校正已登记单毒武器的数值显示与颜色。[适用范围和回退](docs/panel.md#单毒保留编号的任务详情)

11.9.6 维护线沿用 11.9.5 工房、报酬、存档和联机协议。修订降落和击晕回环。近战与弓采用双属性，轻重弩以弹种为准。详情见[装备排版](docs/panel.md)和[发射对照](docs/ammunition.md)。

11.9 调整控怪端离开时的见证时钟、交接后直击识别及同房楼梯检查。请全队更新至相同版本。坏毒烟雾在退场时释放，无目标回位不开放爪击和落地攻击。11.8 增加激光的逐人防御强化检查，调整加强模式的远程选人，修复盾斧猎人辿异吼震的受击动作。高空入场、双属性与楼梯校验继续由本插件处理。玩家版附带试玩说明。见[回放和联机验收](docs/validation.md)与[天廊工房](docs/weapons.md)。

本插件移植 MHF-Z 的「極み傲るドゥレムディラ」。到集会所下位 ★3 接「于世界尽头仰望天穹」、上位 ★7 接「慈悲与严厉的摇篮曲」，或到猎人酒场 G ★4 接「轰鸣于忘却彼方的致死雷光」，从任务板左侧的出发点进入天廊。沿初始朝向直走，直接穿过大门。限时 50 分钟讨伐，击杀后经对面大门到楼梯，全员到齐加速结算。三档分别随原版 `10334`、`10701`、`11408` 解锁。三档契约金依次为 1,200、1,600、2,900 z。全队累计五次力尽失败，猫饭保险沿用 GU。每人一次成功结算至多得到 4 种番人料和 5 种 GU 通用料，包含鬼冻铁与对应龙骨保底。本体基础剥取四次。

| 内容 | 原作 | GU |
| --- | --- | --- |
| 物种 | PC `em167.pac`，高清版模型与纹理 | `em114_00`，物种 114 |
| 任务 | `23649` 讨伐，与 `23648` 击退区分 | `11010015` 下位 ★3、`11010016` 上位 ★7、`11010017` G ★4 |
| 场地 | 天廊入口 `st414`、战斗区 `st398` | [天廊 m74](../frontier-maps/docs/tenrou.md)，0 区单向进入 1 区 |
| 体力与肉质 | 小屋 `dolem_nt.htm` 个体 No.55「極傲」，30,000 | [战斗数据](docs/combat.md)，两份七部位肉质表一致，[模拟器体力倍率](docs/quest.md) |
| 攻击与全体防御率 | [任务倍率](docs/quest.md#攻防倍率) | 下位 6.10 / 0.68，上位 12.00 / 0.52，G 位 20.50 / 0.40 |
| 图标 | 167 无独立任务图，借用同族 132 的图 | `10167`，仅影响任务贴图 |

本机猎人首次入场并实际力尽、活着回到营地、再进战区时，通过剑王 SDK 将 GU 回避保护延长至至少 90 运行帧。只触发一次，不延长队友的保护，也不重置怪物动作。

## 构建与验收

`MHFZ_SDT` 指向本地解压的 `mhfsdt` 二进制表。从仓库根目录运行，按[构建说明](https://github.com/super-wzk/mhgu-mods/blob/0f76432b9c780df37a0de1ccea74eff04a1abcae/docs/build.md)<!--no55-base-->准备 Forge、资源目录与本地 ELF。怪物的 `--vita` 默认为 `research/mhfz/eboot.bin.elf`，原生回放使用 `research/mhgu/main.elf` 和 Unicorn 2。雷番另从 PC 的 `sound/common01.snd` 读取第 35 号请求，见[毒雾声](docs/toxin.md#毒雾声)。生成资源留在各插件的 `dist` 与 `target`。

怪物自带构建时的 EMD 选择表提取和校验。玩家包优先使用 SDK 的 SessionEventsV1 和 QueuedContactV1。缺少相关服务时会尝试兼容路径，具体支持范围以同版本、同控制器回放为准。精简审查树只验证明确启用的接口。可选的 DUREMUDIRA_BLENDER 对原始模型做曲面细化，见[曲面与贴图](docs/geometry.md)。

```sh
python3 plugins/mhgu-sdk-runtime/package.py
python3 plugins/frontier-maps/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
python3 plugins/em114-duremudira/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
nx=plugins/em114-duremudira/dist/em114-duremudira/romfs/nativeNX
python3 plugins/em114-duremudira/tests/host.py
python3 plugins/em114-duremudira/tests/verify_quest.py "$MHGU_ROMFS" --native "$nx"
python3 plugins/em114-duremudira/tests/verify_monster.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_status.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_toxin.py "$MHFZ_SDT" "$nx"
python3 plugins/em114-duremudira/tests/verify_launch.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_balance.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_ranks.py "$nx"
python3 plugins/em114-duremudira/tests/verify_rates.py "$MHGU_ROMFS" "$nx"
python3 plugins/em114-duremudira/tests/verify_carve.py "$nx"
python3 plugins/em114-duremudira/tests/verify_encounter.py
python3 plugins/em114-duremudira/tests/verify_access.py "$nx" \
  plugins/mhgu-sdk-runtime/dist/mhgu-sdk/romfs/nativeNX/plugins/mhgu-sdk.nro \
  plugins/frontier-maps/dist/frontier-maps/romfs/nativeNX/plugins/frontier_maps.nro
python3 plugins/frontier-maps/tests/verify_tenrou.py --replay
```

### 个人发行包

独立发行使用 `bundle.py`，将两只分开构建的番人、独立 m74 和可选任务索引收进 `mods/22-em114-duremudira/`。插件名、资源在 `romfs/nativeNX/` 下的相对路径和 SDK 保持不变。标准玩家包共 136 项，只提供这一个模组目录。手写启用名单需要添加目录名。旧版迁移见[安装说明](PLAY.md#第一次从共享目录换到独立目录)。

```sh
python3 plugins/frontier-maps/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT" --tenrou-only
DUREMUDIRA_GEAR=1 python3 plugins/em114-duremudira/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT"
python3 plugins/em115-duremudira-district2/package.py "$MHGU_ROMFS" --dat "$MHFZ_DAT" --vita "$MHFZ_VITA_ELF"
python3 plugins/em114-duremudira/bundle.py dist/no55 --quest-index "$NO55_QUEST_INDEX"
```

`NO55_QUEST_INDEX` 指向已审查的 `quest_index.nro`，省略该参数只生成带 `-NoIndex` 后缀的开发包。发行时只从独立构建产物收集文件，不从现有游戏目录打包。

### 仅供上游预演的合并构建

下列方式沿用上游评审布局，未收录第二区，也不用于独立发行与安装。

仓库通用构建另有合并地图的方式。如与已安装的古迹等地图共存，发行包使用独立天廊。构建时给 `plugins/frontier-maps/package.py` 增加 `--tenrou-only`，取 `dist/frontier-tenrou` 的 `frontier_tenrou.nro` 和对应资源。旧 `frontier_maps.nro` 若已经注册天廊，则先恢复只含原有地图的版本，不能同时注册两次。

单独测试启用 Forge、SDK、`plugins/frontier-maps/dist/frontier-maps` 和 `plugins/em114-duremudira/dist/em114-duremudira`。更新怪物可只传 `--include-duremudira`。未安装地图或只有古迹时，任务保持锁定。新装时建议同时附带地图，打包器与验收脚本使用相同参数。

```sh
python3 tools/package_release.py --include-duremudira --include-frontier-maps
python3 tools/tests/verify_packed_release.py --include-duremudira --include-frontier-maps
```

怪物和任务归入 `2-frontier-monsters`，地图归入 `3-frontier-maps`。更新旧版时保留其他怪物，用同一份 `frontier_maps.nro` 注册古迹与天廊。不要同时加载整合版和独立试作版。

开发者可单独构建两个插件。天廊与古迹共用地图插件，环境音跟随地图。怪物、任务和专属战斗曲在怪物包中。原表与经典模式门外蓝箱为空，加强模式每位猎人最多领取六瓶特效药。

可选的[天廊工房](docs/weapons.md)提供白皇冰和苍皇冰两条路线，保留旧第三路线的存档编号及升级。R11 将 17 类武器的三条路线统一为稀有度 11。需在打包时启用 `DUREMUDIRA_GEAR=1`。不选工房时无需 XR 武器归档或 NumPy。
