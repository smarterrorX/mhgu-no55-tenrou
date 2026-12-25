# 雷番与天廊 · No.55

面向 GU 1.4 与 MHGURecomp 0.24.1 的独立源码仓库。保留剑王 [mhgu-mods](https://github.com/super-wzk/mhgu-mods) 的代码路径，让怪物、地图和共享转换工具能分开审查。玩家安装请使用经过验证的发布压缩包，直接下载本仓库不能游玩。

| 从这里开始 | 内容 |
| --- | --- |
| [发布记录](CHANGELOG.md) · [源码版本](release.json) | 上游提交、重放树、补丁校验和、单独任务索引校验和 |
| [极傲皇冰龙](plugins/em114-duremudira/README.md) · [游玩与设置](plugins/em114-duremudira/PLAY.md) | 任务编号、平衡、原表与经典及加强模式、构建步骤 |
| [天廊工房](plugins/em114-duremudira/docs/weapons.md) | 31 种素材、17 类武器、三级配方和同队显示 |
| [天廊](plugins/frontier-maps/docs/tenrou.md) | m71 地图、补给、照明、碰撞、入口与楼梯结算 |
| [独立任务索引](separate/quest-index/README.md) | 可选的 GU 多语言任务预载过滤器，单独构建，单独回退 |
| [开发与重放](MAINTENANCE.md) · [发布范围](PUBLISHING.md) | 本地验证、上游升级、PR 预演与发布边界 |

## 11.6.0 双皇冰联机测试

本次基于剑王 [super-wzk/mhgu-mods](https://github.com/super-wzk/mhgu-mods/tree/b680452646e3dfb3bebf8b7130cb9c7a47307a11) 的 `b6804526`。感谢剑王及上游贡献者。另参考 dongshu 的 [MHGU-Frontier-Porting-Kit](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/tree/554339953609226bfccfb117246cab80e040e248) 工作流程。本轮在原框架内实现改动，没有合入该套件的代码或资源。见[来源、许可及联系范本](SOURCES.md)和[实测范围](VALIDATION.md)。

- **两条武器线**　17 类各生产白皇冰（冰＋毒）和苍皇冰（雷＋毒），共 34 把。旧档另有 17 个保留编号可继续强化。斩击斧使用强击瓶。六类武器带动作联动的装饰，长枪采用双螺旋或三螺旋钻刃。
- **任务和战斗**　三档共用天廊，基础体力 30,000，50 分钟，五次力尽。默认经典。出发前可切换原表、经典或加强。修正入场接续与旋转量化，核查雷击、喷射和转身爪击。加强模式的坏毒药剂只在当前任务有效。
- **联机**　换主时先核对已经结算的部位和体力。仅在其余成员对同一状态达成一致、余量可确认时采用累计补偿。主机退出导致整个房间断开时不能靠它保持房间。试玩版的本机多端记录与真实跨电脑验证分别列在[验收记录](VALIDATION.md)。
- **安装**　玩家包不包含共享 SDK、Adam、XR 或额外启动器。全队先核对游戏、SDK、雷番、装备和技能配置。

如果只想快速检查命中、换主与粒子释放，先用 [轻量回放](MAINTENANCE.md#轻量回放)运行 Rust 用例。可以追加本地 GU 代码回放，全程无需启动图形窗口。

### 安装前注意

剑王 [高编号武器的装备规则](https://github.com/super-wzk/mhgu-mods/blob/b680452646e3dfb3bebf8b7130cb9c7a47307a11/plugins/mhgu-sdk-runtime/docs/equipment.md)采用带参数的 V3 附档。启动前同时备份 GU 系统档、SDK 角色附档及配装。联机全队使用同版。升级到 V3 后，旧 SDK 无法读取新附档，勿单独用旧备份覆盖新进度。本仓库的旧版装备安装工具仍只接受其原来核验过的运行时，试玩包不会运行它。

先装同一份剑王包和各自已确认兼容的扩展，最后合并雷番压缩包的 `mods` 目录。整目录替换上游的 `2-frontier-monsters` 和 `3-frontier-maps` 会连同雷番和天廊一起移除，此时再覆盖同一版雷番即可。避免把缺少资源的存档带进工房保存。

## 快速验证

准备 Python 3.11 以上、Git 和一份本地剑王源码库。下面以两个仓库在同一目录为例，命令在本仓库根目录运行。

```powershell
py -3.12 -B maintenance/source.py ../mhgu-mods
py -3.12 -B maintenance/source.py ../mhgu-mods --export ../no55-export
```

第一条命令只读上游对象，用临时索引重建并重放补丁。第二条命令额外生成新目录。选择以下一种路径，避免重复套用。

| 目的 | 应用顺序 |
| --- | --- |
| 上游代码审查 | 从固定提交应用 `No55-review.patch`，核对 `review_tree`。其中包含拟审查的通用会话扩展，不含私有兼容入口。 |
| 从审查版还原玩家版 | 在上一步的结果上应用 `player-only.patch`，核对 `tree`。 |
| 一次还原玩家版 | 从固定提交只应用 `No55.patch`，核对 `tree`。 |

`quest-index/` 单独构建。补丁仅在开发工作树应用，不能直接放入游戏目录。脚本不联网、不推送、不修改游戏和上游索引。

## 本机构建额外输入

PC 原表 435、436 不入库。`package.py` 由本地资源生成 `target/assets/bindings.rs`。若要在构建前再核对 576 个表位，给上面的命令添加 `--emd $env:MHFZ_EMD`。保持源码目录与生成文件、存档、日志分开。

## 源码布局

- `plugins/`、`crates/`、`tools/` 存放新增源码、配置、测试和文档。`shared.patch` 只放对上游已有文件的修改。
- [范围清单](scope.json) 明确列出路径、固定提交和复用的 Forge 构建文件。上游自带的构建模板在重放时读取，独立任务索引也按同样方法还原模板。
- 共享文档和部分相对链接要在应用补丁后的完整源码树内查看。构建需要本地的 GU、MHF-Z 和 Forge 输入。仓库不附带模型、纹理、音频、游戏数据、可执行插件、个人档案或第三方整合包。
- 通用 SDK 改动保存在补丁及新增源码中。玩家兼容入口按导出目标拆分，SDK 二进制和第三方整合包不入库。

本仓库暂未为维护者新增的内容指定统一开源许可。上游及其他第三方声明照原范围保留。[发布范围](PUBLISHING.md)列出代码、素材、署名和提交上游的边界。未向上游发起合并请求。
