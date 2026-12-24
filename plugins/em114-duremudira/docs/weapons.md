# 天廊工房

[17 张武器表](../weapon)各有冰、毒、雷三条路线。每把可独立生产，满级为三级。武器按 WPN9 的装备编号与等级存档，外观按每件对应的归档载入。[联机说明](network.md)涵盖原生武器与额外三类的降级显示。

## 素材与升级

[任务](../quest.json)第一组首格为鬼冻铁 15 个，[第二组](../quest_rewards.json)的首格按难度固定 5 个阶段材料。三步配方分别消耗下列材料，其他辅料按武器而异。每把升满共需鬼冻铁 25 个。加强药剂只在任务内使用。

| 操作 | 材料来源 | 阶段材料 | 鬼冻铁 | 太古之希石【青】 |
|---|---|---|---:|---:|
| 生产 | 集会下位 ★3 | 古龙种的厚鳞 ×2 | 5 | 0 |
| 二级 | 集会上位 ★7 | 古龙种的刚爪 ×3 | 8 | 0 |
| 三级 | G ★4 | 古龙种的重壳 ×4 | 12 | 1 |

[本体](../gathering.json)基础剥取四次，无断尾。原表和经典的橙、青、赤、黄、紫希石分别为 8%、4%、22%、30%、16%，溶解剂与润滑油各占 10%。[加强模式](../src/encounter/carve.rs)青石为 11/250，即 4.4%，黄石为 74/250，即 29.6%。每次仍由 GU 抽选一次。上述概率按单次剥取计算。

## 极傲的侵灭

> 极傲的侵灭：坏毒侵蚀，身崩魂灭！攻击将会提高怪物的受击伤害，最高5次累计

只在任务中计算。同一只怪共用 3 秒冷却。持有本系列武器的猎人直接命中并经 GU 扣算后，为该怪增加一层。从下一次结算起，当前防御率每层加 0.05，最多加 0.25。原生怒态或阶段刷新后，以新防御率重新加成。免伤阶段的零倍率保持为零，任何来源的伤害都只结算一次。

其他猎人的直接命中可以维持层数。连续 10 秒无猎人直接命中会失去一层，持续空窗会继续衰减。技能追加报告、饿狼追加打击、毒跳伤及随从攻击不会叠层或延长时间。在多个目标上生效时，手部显示本人参与的最高层。纳刀、猫车和切换武器会收起特效，清空层数由目标和任务状态决定。

特效由 PC 高清版 1402 第 2 号粒子生成，使用共享模型 45 和 77。保留两个原始图层，按五档调整颜色曲线、尺寸和透明度，附着在猎人骨 8、12。只装载专用小归档，不请求怪物模型或声音。

游戏按各端实际确认的命中计算伤害，本插件不替换联机协议。未安装的队友不会获得插件的倍率逻辑和手部显示。命中补偿开启时，已安装端的本地伤害经原有流程上报。不同端的判定、延迟、混装都可能产生差异。

## 外观与存档

编号为 16700 加类型号，再分别加 0、20、40。旧版 20 个编号保留原类型、升级次数和装饰品。16711 沿用原双剑栏位，改为单冰路线。弩枪按 GU 弹种区分路线。显示的攻击力为武器表基础值，实战还有动作值、弹种、斩味与技能等修正。

- [来源表](../gear/catalogue.py)标出本地 PC 资源。大剑使用 wi784 和 wi785，重弩使用 wi786 和 wi787，斩击斧使用 wi788 和 wi789，大锤使用 wk541。其余以天廊武器、wk451、wi295 与本地爆速斧 acaxe003 为底稿。名称、三条路线、外观点缀、配方与成长数值包含本作设计。
- [转换](../gear/geometry.py)按类别保留握点、副手、可动部件及绑定。剑斧使用原始骨 1 至 4，去掉空根和端点。两条重叠发光面只留一条，保留原铰链和转动刃。冰棱、毒晶与雷枝有各自的顶点和棱面。按 GU 每个部件的坐标范围量化后，只移除同一绑定上压成一个点的边所在的面，保留可动关节和 UV 接缝。
- [细分](../gear/finish.py)只处理共享内边，限制新点偏移。[材质](../gear/src/skin.rs)按原贴图分区重建基色、法线与反射，保留透明边界，使用多级纹理。模型只影响绘制，武器动作和攻击接触仍由 GU 或对应的控制器提供。
- 17 张表全部在怪物包自己的目录中按类型命名为 no55.json。模型分布于 51 个专用归档。联机双方宜使用相同的 SDK、武器控制器和本插件。缺少扩展控制器时，试作武器也无法正常显示。请先补齐所需组件再加载已有装备的存档。

## 构建与检查

先按[本体说明](../README.md)构建 SDK 与地图。单独构建怪物可省略以下工房参数。启用工房要准备带 NumPy 的 Python、PC 游戏数据、GU RomFS 与可读取的本地 XR 爆速斧归档。

~~~sh
export NO55_PYTHON="$(command -v python3)"
export NO55_XR_ARCHIVE="$mods/4-xr-weapons/romfs/nativeNX/arc/xr/accel_axe.arc"
p=plugins/em114-duremudira
DUREMUDIRA_GEAR=1 python3 "$p/package.py" "$MHGU_ROMFS" --dat "$MHFZ_DAT"
nx="$p/dist/em114-duremudira/romfs/nativeNX"
plugin="$nx/plugins/em114_duremudira.nro"
sdk="plugins/mhgu-sdk-runtime/dist/mhgu-sdk/romfs/nativeNX/plugins/mhgu-sdk.nro"
python3 "$p/tests/verify_text.py" "$MHGU_ROMFS" "$nx"
python3 "$p/tests/verify_carve.py" "$nx"
python3 "$p/tests/verify_forge.py" "$nx" "$sdk"
python3 "$p/tests/verify_erosion.py" "$nx" "$sdk" "$plugin"
python3 "$p/tests/verify_native_profiles.py" "$nx" "$sdk" "$plugin" "$MHGU_ROMFS"
python3 "$p/tests/verify_profiles.py" "$plugin" "$sdk"
~~~

打包和整包校验使用同一参数组合。工房随怪物构建，地图可单独更新。完整安装需提供天廊 m71。下例包含三个控制器。单独发行的控制器可省略各自的选项，安装端仍需提供相应组件。打包器拒绝混用本体与工房构建。

~~~sh
set -- --include-duremudira --include-frontier-maps --include-tenrou-gear \
    --include-magnet-spike --include-tonfa --include-accel-axe
python3 tools/package_release.py "$@"
python3 tools/tests/verify_packed_release.py "$@"
~~~

配方测试使用 ARM 回放中的合成背包和工房对象，覆盖生产、两次强化、满级限制和 V2 存档重载。十四类原生武器沿用新版 SDK 的 WID2。双方均有对应定义时，广播和单播保留等级与姓名，空位不足时保留同类 GU 载体。另三类独立武器仍核对试作款。使用新版 SDK 保存弩配件或猎虫数据前，请同时备份系统档和 SDK 附档。[V3 迁移说明](../../mhgu-sdk-runtime/docs/equipment.md#旧档迁移)适用于整个装备库。实机多人任务另行验收。
