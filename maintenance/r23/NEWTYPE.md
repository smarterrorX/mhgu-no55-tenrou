# R23-LTS 与剑王 Newtype

本次适配在番人侧完成。沿用剑王的 SDK、Newtype 和数据格式，不分发或修改剑王插件。XR 与 Standard 的任务索引各自独立。请保持剑王配套同版，爆速斧角色选 XR。

## 只读检查

将 `$mods` 设为含有 `load_order.txt` 的模组目录，`$candidate` 为解压后的 `22-em114-duremudira` 目录。使用 Python 3.10 或更高版本，在本文件所在目录执行。

~~~powershell
python -I -B -X utf8 check_newtype.py $mods --edition XR --guardian $candidate
python -I -B -X utf8 check_newtype.py $mods --edition Standard
~~~

不提供 `--guardian` 时检查已有安装。可选的 `--deps` 指向解压后的剑王包根目录，按整层替代模拟，后提供的同名层覆盖前一个。检查器不启动游戏、不复制文件、不改变加载表或存档。返回 0 代表核对项匹配，1 代表需要复核，2 代表输入不完整。用 [检查清单](newtype-pins.json) 核对 SDK、Newtype、四张 NTC、武器控制器、XR 前置和 168 个番人运行文件。说明文档不参与运行文件比较。

`core_matches` 只表示 SDK 与 Newtype 核心匹配，`profile` 再核对武器控制器。11:52 和 12:19 的核心相同，差异在穿龙棍控制器和更新日志。未知摘要表示尚未验证，不能直接推断启动失败。检查器不覆盖所有模组的数据键合并、第三方内部登记或联网行为。

## 验证结果

- 基于剑王 [6fb082cf](https://github.com/super-wzk/mhgu-mods/commit/6fb082cff2106cad0343dd506e23e3eff59c6fbc) 原样构建 SDK、Newtype 和四个 NTC，搭配 12:19 武器层。356 个护甲特效复用逐项校验的剑王原包。它们没有重新生成。本地构建摘要不代表作者未来发行包的摘要。
- GU 1.4 隔离 ARM 回放覆盖 XR 的 34 条、Standard 的 32 条可生产路线。另用剑王 12:19 配套验证 12 条重点路线。共 78 组，每一组都检查 Classic 切换、三级错料拒绝与扣料、存取重读、面板攻击力。双斧附加男女角色的姿势和接触判定对照。回放分别校验原先的 48 字节监听结构与新增反应回调的 52 字节结构。剑王原项目的坚如磐石五级和两种珠子另跑独立对照，未据此推断番人全部特殊招式的效果。
- 隔离实机使用 XR 与单人合成角色。Git 配套的 5 件新外观全部进入任务，读取指定归档并执行动作，其中苍斧、苍弓和苍铳枪记录到猎人命中。白弓和白斧在该组未记录到正命中，分别在 12:19 和 11:52 配套的同一版番人整包中记录到命中。未把不同场次折算成联机通过率。
- 只读检查器做了 25 组核对，包含索引互换、三件核心组件的八种组合和额外同名覆盖。实机正常组仍有 Forge 对 Newtype 约 10 MB 的预算提醒。
- 在 11:52 验证组合上单独加入一套 Adam 精简合并版后，同名 `frontier_equipment.nro` 由后加载的层提供，另有五项补丁清单解析告警及磁斩锤、穿龙棍登记失败。该组在启动检查时已停止。不能根据此结果认为只调整次序即可修复，也不能外推至其他 Adam 版本。需要剑王基线时可在独立副本仅启用下列已测九层。

~~~text
0-mhgu-sdk
equipment-newtype
1-frontier-weapons
2-frontier-monsters
3-frontier-maps
4-xr-weapons
5-mhgu-utilities
8-er-weapons
22-em114-duremudira
~~~

该顺序用于复现九层单人测试。未列出的目录可能被自动追加，独立副本应只放这九层或显式停用其余层。没有验证全部其他作者模组同时启用的组合、真实存档及跨设备联机。
