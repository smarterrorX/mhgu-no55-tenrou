# 天廊工房

## 取材与改编

PC 讨伐任务 23649 的六份数据与小屋任务页、怪物 No.55 行和素材索引交叉核对。小屋任务中的「鬼凍粉」按物品编号 0x3A2D 对齐 PC「鬼凍鉄」和素材索引，简中显示「鬼冻铁」。物品编号采用 20000 加原编号。飞龙种的秘棘 21321 复用剑王霸种冥雷龙的登记。无需第二份 SDK。

[第一组](../quest.json)和[第二组](../quest_rewards.json)各列 12 项，沿用 PC 数量。GU 的首格和抽选逻辑不同，首格分别固定为鬼冻铁 15 个与古龙种的厚鳞 5 个。其余格在本组抽选。每组把近等权素材分到 100 个整数权重中，各项为 8 或 9。没有继承模板额外素材。固定格并不限制一局可得的总数。

[本体](../gathering.json)的五色太古之希石按橙、青、赤、黄、紫依次为 8%、4%、22%、30%、16%，太古之溶解剂和太古之润滑油各 10%。基础四次，无断尾。未使用的特效药由[补给逻辑](toxin.md)收回，不参与配方。

| 类型 | 代号 | 取材 |
| --- | --- | --- |
| 王皇冰、王冥冰大剑 | 16700、16720 | wi784、wi785 |
| 王皇冰、王冥冰重弩 | 16704、16724 | wi786、wi787 |
| 王皇冰、王冥冰剑斧 | 16708、16728 | wi788、wi789 |
| 迪奥系列大锤 | 16702 | wk541 |
| 片手剑、长枪、轻弩、太刀、铳枪、弓、双剑、笛、操虫棍、盾斧 | 16701、16703、16706、16707、16709–16714 | 天廊武器改制。操虫棍和盾斧另做握持、盾面转换 |
| 磁斩锤、穿龙棍、爆速斧 | 16716–16718 | wk451、wi295、XR acaxe003 改制 |

七把边境武器保留原型，说明翻译自 PC 文本。其余十三把沿用天廊风格并补写描述。配方、解锁路径、三级成长与数值按 GU 设计，未将联动和活动兑换条件当作原生雷番掉落。

## 登记与构建

[分类型登记](../weapon)使用上游表结构。生产和两次强化消耗鬼冻铁 3、5、7 个。每把独立生产，二级和三级材料见对应的 `forge_recipe` 和 `upgrade_recipe`。满级无后续配方。两条路线的大剑、重弩和剑斧不占用同一个存档编号。沿用剑王 WPN9 生成道具、金币和存档交易。扩展武器需现有的 W16、W17、W18 控制器。

[转换工具](../gear)读取本地 PC 模型和 GU 模板，分别生成手持和副手部件，使用各自的骨架、材质及多级纹理。斩击斧沿用霸斧的剑斧部件映射思路。MTtools_v12 的武器检查流程用于核实 14 类模板，构建本身不依赖本地工具路径。仅随雷番分发 20 个专用归档和 17 份清单。未覆盖共享武器表、控制器、SDK 或装备兼容层。

在上游工具中合并整包时，使用 `--include-duremudira --include-frontier-maps --include-supremacy-doragyurosu --include-magnet-spike --include-tonfa --include-accel-axe` 同时选入地图、共享素材和三类动作。独立包只附带本项目资源，不含这些现成的武器控制器。整包工具会比对源清单和输出，检查 17 张武器表及 20 个归档是否齐全。

在[构建环境](../README.md#构建与验收)中使用带 NumPy 的 Python 和本地 XR 爆速斧归档。以下命令从仓库根目录执行，`sdk` 指向用于联机的剑王运行时。若要测试独立的武器转换，`work` 应为空目录，与正式游戏分开。

```sh
export NO55_PYTHON="$(command -v python3)"
export NO55_XR_ARCHIVE="$mods/4-xr-weapons/romfs/nativeNX/arc/xr/accel_axe.arc"
p=plugins/em114-duremudira
sdk="$mods/0-mhgu-sdk/romfs/nativeNX/plugins/mhgu-sdk.nro"
"$NO55_PYTHON" "$p/gear/assemble.py" "$MHGU_ROMFS/nativeNX" "$MHFZ_DAT" "$work"
nx="$p/dist/em114-duremudira/romfs/nativeNX"
plugin="$nx/plugins/em114_duremudira.nro"
python3 "$p/tests/verify_carve.py" "$nx"
python3 "$p/tests/verify_forge.py" "$nx" "$sdk"
python3 "$p/tests/verify_native_profiles.py" "$nx" "$sdk" "$plugin" "$MHGU_ROMFS"
python3 "$p/tests/verify_profiles.py" "$plugin" "$sdk"
```

配方测试在 ARM 回放里用合成背包和工房对象运行生产、两次强化和 V2 存档重载。通讯测试使用原生写入和读取过程检查入门款、同版外观和试作款。离线回放不能替代实机联机，测试角色与正式存档分开。见[联机说明](network.md)。
