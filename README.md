# 雷番与天廊 · No.55

面向 GU 1.4 与 MHGU Recomp 的独立开发仓库。保留剑王 [mhgu-mods](https://github.com/super-wzk/mhgu-mods) 的代码路径，让怪物、地图和共享转换工具能分开审查。玩家安装请使用经过验证的发布压缩包，直接下载本仓库不能游玩。

| 从这里开始 | 内容 |
| --- | --- |
| [发布记录](CHANGELOG.md) · [源码版本](release.json) | 上游提交、重放树、补丁校验和、单独任务索引校验和 |
| [极傲皇冰龙](plugins/em114-duremudira/README.md) · [游玩与设置](plugins/em114-duremudira/PLAY.md) | 任务编号、平衡、原表与经典及加强模式、构建步骤 |
| [天廊工房](plugins/em114-duremudira/docs/weapons.md) | 31 种素材、17 类武器、三级配方和同队显示 |
| [天廊](plugins/frontier-maps/docs/tenrou.md) | m71 地图、补给、照明、碰撞、入口与楼梯结算 |
| [独立任务索引](separate/quest-index/README.md) | 可选的 GU 多语言任务预载过滤器，单独构建，单独回退 |
| [开发与重放](MAINTENANCE.md) · [公开前检查](PUBLISHING.md) | 本地验证、上游升级、PR 预演与发布边界 |

## 快速验证

准备 Python 3.11 以上、Git 和一份本地剑王源码库。下面以两个仓库在同一目录为例，命令在本仓库根目录运行。

```powershell
py -3.12 -B maintenance/source.py ../mhgu-mods
py -3.12 -B maintenance/source.py ../mhgu-mods --export ../no55-export
```

第一条命令只读上游 Git 对象，在临时索引还原全部改动并重新应用。第二条额外生成全新的导出目录，含 `No55.patch`、`quest-index/` 和 `release.json`。脚本不联网、不自动推送、不修改游戏、上游文件或上游索引。源仓库目录需要允许创建临时文件。未装 Windows Python 启动器时，可将 `py -3.12` 换成本机 Python 3.11 以上的命令。

## 本机构建额外输入

原始 AI 脚本 435、436 的权重没有收入 Git。构建前先将 `MHFZ_EMD` 指向本地已解包的 `mhfemd` 文件，通过下面命令替代普通导出，并保留环境变量直至测试和构建结束。

```powershell
py -3.12 -B maintenance/source.py ../mhgu-mods --export ../no55-build --emd $env:MHFZ_EMD
$env:NO55_SELECTOR_RS = (Resolve-Path -LiteralPath ../no55-build/local/selector.rs).Path
```

输出的 `local/selector.rs` 只作为本地编译输入，不放入上游目录或提交。导出的补丁本身仍不含原表。生成过程核对表结构、18 行共 576 个表位和参考摘要，格式或版本不符时停止。详见[构建和验证](MAINTENANCE.md)。

## 源码布局

- `plugins/`、`crates/`、`tools/` 存放新增源码、配置、测试和文档。`shared.patch` 只放对上游已有文件的修改。
- [范围清单](scope.json) 明确列出路径、固定提交和复用的 Forge 构建文件。上游自带的构建模板在重放时读取，独立任务索引也按同样方法还原模板。
- 共享文档和部分相对链接要在应用补丁后的完整源码树内查看。构建需要本地的 GU、MHF-Z 和 Forge 输入。仓库不附带模型、纹理、音频、游戏数据、可执行插件、个人档案或第三方整合包。
- 本地兼容性实验与单独 SDK 二进制留在仓库外。此仓库的验证结果只涵盖源码重放。游戏内验收范围见版本对应的测试记录。

保持私有，公开前先完成代码来源和许可核对。没有自动向上游发起的合并请求。
