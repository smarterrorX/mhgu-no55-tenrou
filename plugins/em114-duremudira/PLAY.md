# 雷番与天廊 · 11.3.0

**极傲皇冰龙 No.55　｜　GU 1.4　｜　MHGURecomp 0.23.5**

## 安装和联机

1. 先装好能正常运行的 Forge 和剑王边境整包，包含配套 SDK、边境怪物及武器类别。Adam 新增武器和 XR 怪物包可选。联机前，全队核对游戏、SDK、雷番、装备、技能和影响伤害的设置。
2. 退出游戏，备份现有模组和存档。把 ZIP 中的 `mods` 合并到游戏根目录。只替换压缩包内同路径文件，不要删除其他怪物或整个共享文件夹。常规分目录独立版可以覆盖更新。
3. 启动后到飞行酒馆接集会所下位 ★3「远古的天穹之塔」。开局可在日志找到 `build=11.3.0`。请勿混用旧版。多人游玩优先使用无装备错误的已验证组合。

包内只有三个目录。`2-frontier-monsters` 提供雷番与任务，`3-frontier-maps` 提供天廊，`No55-QuestIndex` 减少酒馆预载的其他语言任务文本。后者在切换游戏文字语言后需重启。若已有其他任务索引筛选器或需同时显示多国语言，退出游戏后可单独移出 `No55-QuestIndex` 测试，资源占用可能增加。

## 天廊工房

三档讨伐共用 24 种报酬素材和 7 种本体素材。结算选「送往道具箱」，移动光标逐格领取。两组首格分别给鬼冻铁 ×15 和古龙种的厚鳞 ×5，其他格还可抽到同类素材。尸体可基础剥取四次，五色太古之希石、太古之溶解剂和太古之润滑油从这里取得。没有断尾剥取。报酬金、HRP 和契约金设置沿用上版。

| 工房操作 | 材料 | 结果 |
| --- | --- | --- |
| 武器生产 | 鬼冻铁 ×3、古龙种的厚鳞 ×2 | Lv.1 |
| 第一次强化 | 鬼冻铁 ×5、灵鹤石 ×3、对应报酬素材 ×2 | Lv.2 |
| 第二次强化 | 鬼冻铁 ×7、白鸠石 ×3、对应报酬素材 ×2、本体素材 ×1 | Lv.3 满级 |

在铁匠铺按武器类别找皇冰系列。大剑、斩击斧、重弩各有王皇冰与王冥冰两条路线，大锤从「迪奥古尼亚」开始。其余 13 把为天廊主题改制，其中爆速斧以 XR 机关改装。边境原型的说明据 PC 文本翻译，改制款有创作补充。所有配方、面板和三级成长为 GU 适配。

- 使用剑王的 `1-frontier-weapons` 和 `4-xr-weapons` 或匹配的同类控制器。少装某个扩展类别时，不能用本包补齐它的动作。请先确认磁斩锤、穿龙棍和爆速斧的试作型能正常使用。
- 在双方都能接的普通任务里，未装雷番的队友看见同类入门武器，例如铁剑、铁刀。三种扩展武器显示各自的试作型，观察者也要装对应武器类别。双方都有本版且资料匹配时显示雷番款。角色信息带有临时主人名时，常规武器只同步外观，队友的状态栏可能仍显示入门款。名字过长或其他插件用完预留位置时保留兼容外观，不截断名字。单独安装本包无法让未安装天廊和雷番的玩家接这三项任务。
- 旧档原有武器、珠子和配装无需迁移。日后移除雷番前先换回其他武器并备份完整存档，包含 `system` 和 `mhgu-sdk-*.json`。雷番武器和素材依赖本包定义。缺失时先恢复对应模组再读档。

## 旧版升级和装备风险

- 本包只增加独立的雷番武器表，沿用现有 SDK、其他武器清单、存档及加载顺序。旧 11.1.4 同队包写入的装备组件不会自动撤销。若已经更新第三方模组，按各自说明核对配套版本。不要用旧同队包覆盖新环境，也不要按武器编号批量转换旧档。
- 看到 `equipment session unavailable`、`Rejected native weapon` 或 `upgrade_points` 解析错误时，先退出核对 Newtype、Adam 和共享 SDK 的组合，避免在缺少装备定义时保存。雷番无法代替装备插件维护角色数据。
- 早期 `8-Duremudira-No55` 和包含 m71 的旧合并地图会重复注册。已有独立版保留原目录，旧合并版按原作者说明恢复对应的地图插件。不要移除其他地图需要的 `frontier_maps.nro`。
- 回退时退出游戏，按本包清单从备份还原同名文件。自行修改过的文件请先留好副本。

## 11.2.3 猫车返场

- 本人力尽并回营后，再次进入战区时获得一次 90 个 GU 运行帧的回避保护，按 60 帧约 1.5 秒。已有更长保护时不缩短。首次进场、队友力尽、普通切区和任务结束均不触发。怪物仍会攻击，队友的动作及判定不变。
- 全队统一雷番版本。装备扩展和旧档兼容需单独核验，本包不修改既有武器或存档。

## 11.2.2 五猫与剑王新版适配

- 本包以剑王 202612231731 整包和 mhgu-mods 的 bb7437a2 源码为基准。先确认模式菜单、武器与配装正常，再接任务。新旧运行时、装备清单和控制器不要交叉覆盖。
- 先单独验证剑王整套与雷番。Adam 拓展武器的穿龙棍、磁斩锤插件与剑王有同名路径，加载顺序会改变实际启用的控制器。旧档有扩展装备时，停用组件前请完整备份，使用独立测试角色验证，不要在显示 Missing 时保存。本包不带 SDK、Adam、装备桥接或去重清单。
- 这次更新冰甲局部几何、法线与中距离贴图，保留骨架及所有攻击判定数据。怪物与猎人音效采用上游新的分组和并发限制。天廊仍单独加载。

## 保留的 11.2.0 修复

- 远程交接时，前一轮已完整结算且旧序号超出接收窗口，新箭改用最新核实的状态。多人报告的部位倍率按有效接收次序选取，重复包不改变顺序。补算前复核部位倍率，预计会触发破位则保留原生结果。
- 最后一个雷番退出时，归还本插件持有的加强吼震动作缓存引用。保留猎人模型仍在使用的动作。回城日志 `tracked=0 pulses=0` 表示两张特效跟踪表已清空，`srqr` 和 `lmt` 分别记录本次归还的音效与动作引用数。经典和原表通常为 `lmt=0`。日志不代表画面已加载完毕。
- 此次素材与武器更新沿用原有的雷番动作和伤害平衡。跨电脑丢包、控怪端猝退前未送达的最后几击、多人同部位同时破位仍有局限。建房者退出可能关闭房间。

## 出发前选择模式

在 GU 暂停菜单中打开 **选项 → 第 4 页第 4 行 → 极傲皇冰龙模式**。若先看到边境技能子菜单，进入其中的“选项”。按 A 编辑，左右选择，按 A 确认或 B 取消。

每次启动默认 **经典**。出发后修改只影响下一次任务。联机时本局采用控怪端确认的模式，建议出发前统一选择。进出场无额外弹窗。

- **原表** 按边境原有的距离、角度和怒态表选招。原表允许连续重复。伤害招式附带雷伤、雷异常和 GU 紫毒姬剧毒。有效防御、抗性和受击保护会影响实际结果。纯吼震不附毒、雷。
- **经典** 适合喜欢 10.2 出招节奏的队伍。用旧选择器判断距离、重复招和锁定目标的武器。远程猎人还能触发两组左右镜像派生。沿用新版侧撞锁向、攻击判定和特效，使用原表的剧毒与雷异常。没有加强版坏毒、辿异吼震或 5% 追加连段。
- **加强** 使用同一套表。抽到与上一招相同的一组动作时，从当前行的其他招式中再选。左右镜像视作一组，已开始的连招继续执行。已锁定远程猎人时，仅在两种指定前摇中增加 5% 转向幅度。保留坏毒、辿异吼震，以及首次存活且剩余体力不高于 5% 时的一次七套派生。死亡会中断连招。
- **坏毒** 仅由加强模式的指定攻击触发，成功防御吼震或触发格挡点也可能中毒。发作时防御降到 1，持续 60 秒，5 秒后开始扣血，每 16 个运行帧扣 1 点。重复命中不刷新，剧毒不会叠扣。普通解毒药不能解除坏毒。
- **特效药** 加强模式下在通道面向大门左侧的蓝箱里领取，每人每局 6 瓶，一次取完。背包请留够整组空间。丢弃、力尽、重新进区或换主都不补发。只解除坏毒，保留雷异常。未用完的特效药在任务结束时回收，不能带回酒馆。原表和经典的蓝箱留空。

## 任务和结算

| 受理地点 | 任务 | 攻击倍率 | 最终防御率 |
| --- | --- | ---: | ---: |
| 集会所下位 ★3 | 远古的天穹之塔 | 6.10 | 0.68 |
| 集会所上位 ★7 | 童话：永生的巫女与禁忌的门番 | 12.00 | 0.52 |
| 猎人酒场 G ★4 | 轰鸣于忘却彼方的致死雷电 | 20.50 | 0.40 |

三档基础体力均为 **30,000**，跟随房主的任务体力倍率。1.1 倍为 33,000，2 倍为 60,000。若数值不符，请先检查单独任务倍率。防御率越低，雷番承受的伤害越少。G 位使用 GU 原生第 126 档。连续命中和大招都可能致命。

沿通道直行过门。限时 50 分钟，三档任务均为全队累计五次力尽失败，猫饭保险遵循 GU 规则。猫车送回门外。讨伐后全员到对面楼梯可提前结算。未齐时按一分钟倒计时结算。记得先剥取，再走楼梯。

## 反馈

回城后移动视角查看人物、随从、武器和建筑，进准备区后再回酒馆。发现黑屏、人物缺失、掉帧或伤害不同步时，请在下次启动前另存各端同场的 log.txt，记录星级、模式、武器、体力倍率、发生时间与掉线席位。对外发日志前请移除个人信息。

## 上游源码声明

本包使用 [super-wzk/mhgu-mods](https://github.com/super-wzk/mhgu-mods/tree/bb7437a2d53996c14dd3019b97c16293096cff9a) 的代码。以下声明保留上游原文，游戏资产另计。

MIT License

Copyright (c) 2026 super-wzk and mhgu-mods contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

---

Scope

This license covers the project's original code and documentation. It excludes
all game assets, including extracted, converted, or embedded game assets.
Rights to those assets remain with CAPCOM and their respective owners.
Third-party materials retain their original copyright notices and licenses.
