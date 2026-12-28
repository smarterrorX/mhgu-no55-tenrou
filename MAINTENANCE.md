# 开发、升级与 PR 预演

## R16 重放顺序

先按下方说明恢复完整树，再按[雷番构建](plugins/em114-duremudira/README.md)准备宿主、地图与第二区。独立场地构建给 `frontier-maps/package.py` 加 `--tenrou-only`。发行宿主由 `TENROU_BUNDLE=1` 和 `DUREMUDIRA_GEAR=1` 共同控制。开发拆分时不设置前者。两种方案都只登记一次场地，不能复制上一代地图插件。

1. 验证 87 的门、楼梯、营地、两区、语言路径和同装 71/74。再检查任务日间编号、外置 EXT 与打入 ARC 的副本。只改任务清单不能迁图。
2. 第二区先生成完整 ARC，按[独立资源检查](plugins/em115-duremudira-district2/docs/compact.md)在新目录产生精简版。固定输入校验时保留完整成品，不将它与精简版叠放。
3. `bundle.py` 接受分别指定的 `--monster`、`--map-root`、`--district` 和 `--quest-index`。独立地图的 NRO 用于验证来源，不再放入玩家包。打包后逐条核对 manifest 和有效资源路径。
4. 代次和切区影响抛飞、发射与伤害收据。先测动作入口、分段回环、猫车、退出、重新进入、前后代次，再用实际队伍核对。受击、发报、采纳、实际扣血和毒伤各自有独立证据，不能简单相加。第二区四端日志可按[复核方法](maintenance/district/README.md)独立整理。

## 双番人构建和审查

`scope.json` 的模板由同一固定上游提交读取。两只番人的五个构建基础文件都从原模板恢复，核对路径、原始字节、文件树和是否发生上游占用。维护库只保存一次模板信息。第二区的选招表与雷番各自从本地 EMD 构建，不能签入生成绑定、私有导出、原始资源和已打好的 NRO。

先依次检查[番人 SDK](crates/tenrou-sdk/README.md)、[雷番宿主](plugins/em114-duremudira/README.md)、[第二区](plugins/em115-duremudira-district2/README.md)和[天廊](plugins/frontier-maps/docs/tenrou.md)。双番人的任务与怪物分开构建。接取依赖、同名服务冲突和失配回退都应通过后，再从独立输出目录发布玩家包。

审查用补丁保留第二区和宿主的版本化连接，排除个人打包与装备适配入口。个人发行前在同一棵树上恢复玩家差异层，核对最终文件树和摘要。不将发行树直接作为剑王合并请求。职责边界和改动范围见[来源记录](SOURCES.md)。

## 还原当前版本

维护库是独立 Git 历史。要向剑王提交改动，在基于剑王历史的另一份干净工作树内操作。已存在的未提交内容可继续保留在原目录。

准备包含 `scope.json` 指定提交的本地剑王仓库。以下是 PowerShell 示例，路径按实际目录调整。输出目录须为新目录。命令执行失败时停在出错处，尤其不要在应用补丁失败后继续提交。

```powershell
$upstream = "../mhgu-mods"
$base = (Get-Content -Raw -LiteralPath scope.json | ConvertFrom-Json).base
py -3.12 -B maintenance/source.py $upstream --export ../no55-export
git -C $upstream worktree add -b monster-port/no55-review ../no55-review $base
git -C ../no55-review apply --index --check --whitespace=error ../no55-export/No55-review.patch
git -C ../no55-review apply --index --whitespace=error ../no55-export/No55-review.patch
git -C ../no55-review diff --cached --check
git -C ../no55-review diff --cached --stat
git -C ../no55-review write-tree
```

最后一条命令应与 `release.json` 的 `review_tree` 一致。脚本校验的是提交内容，未读取上游工作区的游戏文件。可在另一目录重复运行，输出的补丁应有相同 SHA-256。若为浅克隆且没有基准对象，需先在剑王仓库补齐对应提交。

## 上游更新预演

先让本地剑王仓库取得目标提交。以下命令只读取本机已有对象，把两个版本放到临时 Git 索引中检验。将示例中的引用替换为准备核对的分支或提交。这里的目录指向保留剑王完整历史的仓库。

```powershell
$upstream = "../mhgu-mods"
$candidate = git -C $upstream rev-parse --verify 'upstream/main^{commit}'
if ($LASTEXITCODE -ne 0) { throw "请先核对本机的上游引用" }
py -3.12 -B maintenance/source.py $upstream --trial $candidate
if ($LASTEXITCODE -ne 0) { throw "预演失败，请检查提示中的路径和提交" }
```

工具先验证固定版能还原，再在目标提交上分别应用审查补丁、玩家层及完整补丁。两条路径的玩家树必须相同。预演保留实际增删内容及空格差异，允许行号移动。目标不是基线后继、模板变化、新增文件重名、冲突，或某段改动已被上游吸收时均会停止。临时仓库退出后清理，不切分支、不改工作区、不推送，也不更新版本锁定文件。

成功时记录 `candidate`、`review_tree` 和 `player_tree`。逐项检查 `shared` 中共同改动的文件。目标的 SDK、工具链、资源、编号、授权和运行时行为仍需另外审查。预演不执行目标仓库的程序，不替代编译和联机测试。已通过的一个例子见[兼容记录](VALIDATION.md#剑王上游更新预演)。

## 11.9.9 番人 SDK 与发行

[番人 SDK](crates/tenrou-sdk/README.md) 为本项目内容库，运行端复用已注册的剑王服务。先在重建树运行 `cargo test --manifest-path crates/tenrou-sdk/Cargo.toml`，再按[插件首页](plugins/em114-duremudira/README.md#个人发行包)组装独立包。标准包的三个 NRO 位于同一个 `romfs/nativeNX/plugins` 下。用前一独立版核对暴露路径和摘要，不沿用三目录覆盖方式。任务索引仍可作为独立工程编译。

用旧版 NRO 作为 `verify_venom_ticks.py --reference` 的参数，分别核对三档、原表、经典、加强、技能、反例和实际 HP 变化。玩家差异中的兼容回调不应进入上游审查树。

## 11.9.8 玩家与审查路径

工房继续使用通用交易入口。构建时启用 `DUREMUDIRA_GEAR=1` 并传入配套资源，按[工房文档](plugins/em114-duremudira/docs/weapons.md)核对 17 张武器表。单独运行 [verify_quest.py](plugins/em114-duremudira/tests/verify_quest.py) 检查两栏报酬，再在每一套 SDK 上用同一成品运行 [verify_carve.py](plugins/em114-duremudira/tests/verify_carve.py)、[verify_forge.py](plugins/em114-duremudira/tests/verify_forge.py) 和 [verify_legacy.py](plugins/em114-duremudira/tests/verify_legacy.py)。实际联机另看各端报酬选择、领取记录、回城重读和真实库存变化。

导出后将地图 m87 与任务 `required_map` 一起核对。先编译地图目标，再编译怪物，另跑两种大森林和天廊的注册顺序。m71 单独存在时，雷番任务应保持不可用。共用粒子调用需要 `crates/mhgu-sdk/src/particle.rs` 中的同步批处理接口，不能单独在未提供该接口的旧源码上构建内容插件。

两条重放路线分别应用完整差异，或先应用审查差异再应用玩家差异。最终的 Git 树必须都等于 `release.json` 的 `tree`。运行时 SDK、第三方组件和用户私有资源不在重放输出中。

先验证 `release.json`、`scope.json` 与两份差异补丁。执行 `maintenance/replay.py --help` 核对当前参数。完整玩家源码与面向上游的审查材料分开生成，专门用于现有发行 SDK 的兼容入口只保留在玩家路径。新顺序工坊和 SDK 实验不在这里。

- 工房验证加入弓箭的主箭与分箭、旧号和异常瓶、轻重弩的普通与特殊射击、稀有度、控件切换与真实动作恢复。控制器较旧时用 `--stock-extension` 单独统计只显示强化等级的格子。
- 战斗记录要分开核对面板基础值、有效技能、主属性分量、异常抽选、进队和实扣。目标已中毒时的附加追击另做一组。请在旧号、切换角色及缺配套时验证没有残留。
- 加强模式在 30,000 血时分别检查 15,000 / 14,999 和 6,000 / 5,999，最后检查 1,500 / 1,499 / 1。第二次原生血量技若被中断，不能事后补放完整连段。
- 本地发布复核须同时验证 SDK 单独运行和配套 Adam 的运行路径。菜单、模型、协议、战斗、回城分别留据。不要将原版和审核版路径混放在一个工作目录。

## 11.9.5 审查、独立编译和本地原表

复核原包时使用 `v11.6.0` 的清单和脚本。继续开发时使用 `main` 的清单和脚本。本次维护候选与上游基点见 [release.json](release.json)。上游基线变化后，即使运行代码相同，完整源码树也会变化。比较时请成对使用版本、基线、审查树和玩家树。

上述预演只还原审查版。要恢复玩家兼容版，请在独立开发树从固定提交应用 `No55.patch`，或从审查树再叠加 `player-only.patch` 得到 `tree`。完整补丁与分拆补丁不能重复叠加。导出工具在临时索引中复核这两条路径。

建议按天廊地图、通用会话、转换工具、怪物与任务、装备、侵灭与手部特效、高清与联机改进依次审查。地图可先独立构建。检查无注册时原有行为及回滚路径，避免私有兼容入口再次占用共享挂钩。独立 QuestIndex、装备助手与第三方包不进入这组 PR。准备合并前核对 [SOURCES.md](SOURCES.md)。

构建前按插件说明配置本地资源。命令参数 `--emd` 只用来交叉验证原始 EMD 的摘要，实际构建由 Rust 资源工具读取本地数据。下面是玩家版的独立构建入口。主机 Python 需满足插件依赖，完整模型处理需配置 `DUREMUDIRA_BLENDER`。审查版地图使用上游默认构建方式，省略独立模式参数。

```powershell
$env:DUREMUDIRA_GEAR = "1"
py -3.12 -B plugins/frontier-maps/package.py $env:MHGU_ROMFS --tenrou-only
py -3.12 -B plugins/em114-duremudira/package.py $env:MHGU_ROMFS
py -3.12 -B plugins/em114-duremudira/tests/host.py
```

### 为什么有审查版和玩家版

审查层集中在新地图、通用会话接口和内容。玩家层附加兼容入口。已有匹配服务时优先使用 SDK，服务明确拒绝登记时不重复安装。核对挂钩要分清实际启用的注册数和源码中可能出现的地址。

11.9.5 的联机检查使用四份同局日志。先按任务与控怪者的变化对齐，再区分原始直击、接管前后快照和额外实扣。补账开始时的等待、全员签收和停用原因看 `[em114-reconcile]`。进入原生结算前仍可能被拒绝，请再核 `[em114-reject]` 和 `[em114-resume]`。额外入队与下一帧实际扣血分别保留。

`maintenance/party_logs.py` 提取上述记录以及楼梯决定 `[em114-stairs]` 和资源退场 `[em114-fx-end]`。日志不含新标记时相关数组为空。正常的一分钟返回也可以成功，不能用它证明楼梯提前生效。断线、未击杀、缺日志和实机异端验证分别登记。

## 轻量回放

默认在这个源码库的根目录执行第一行。只需 Python 3.11 以上、支持 2024 版的 Rust 工具链和本机链接器。命令在临时目录编译一份测试程序，以单线程运行协议和粒子生命周期测试，用完自动清理。另两行检查发布保护和四端日志复核本身。

```powershell
py -3.12 -B maintenance/replay.py
py -3.12 -B -m unittest discover -s maintenance -p test_source.py
py -3.12 -B -m unittest discover -s maintenance -p test_party_logs.py
```

[命中序列](maintenance/verify_volley.rs)只含座位、部位和数值。实测部分取实际应用顺序。以不同控制者、接管者、血量、数据顺序和已结算状态逐发断开属于模拟。回放直接引用玩家源码中实际的 `PartStream` 和 `Balance`，不启动游戏，也不读取存档。

已在单独目录还原、构建玩家版并备好本地 GU 1.4 ELF 时，可继续用剑王的 ARM 测试框架运行已编译的 SDK 和怪物插件。设置 `NO55_PLAYER` 指向玩家版工作树，`NO55_SDK_NRO` 指向要验证的 SDK 文件。`--sdt` 和 `--emd` 两项可选，后者还需要本地 Vita 测试输入。按插件测试说明安装 Unicorn 等依赖。

```powershell
py -3.12 -B maintenance/replay.py --tree $env:NO55_PLAYER --sdk $env:NO55_SDK_NRO --romfs $env:MHGU_ROMFS --sdt $env:MHFZ_SDT --emd $env:MHFZ_EMD
```

加上 `--workshop` 可回放入队时序、冰毒与雷毒、双剑开合。需要已按玩家版构建并开启装备。

加上 `--reactions` 可从三档任务的 GU 伤害队列检查气绝，再逐项跑普通前摇、血量技和不可打断阶段。单独运行可用 `py -3.12 -B maintenance/verify_reactions.py $env:NO55_PLAYER $env:NO55_SDK_NRO`。测试调用引擎原生破位计数和重置，直接给定动作采样位置，核对 8 帧硬直。它不检测挥击轨迹是否击中怪物。

脚本会核对玩家版 Rust 源码和插件测试目录的 Python 文件，打印实际 NRO 的 SHA-256，并检查结束时文件没有变化。扩展回放在三档任务上运行猫车、保险、门、楼梯与缺员超时结算。变更后按影响范围加测四人真实组队、控制权交接、楼梯、渲染及多次回酒馆。只读日志工具见下文。轻量测试无法判断显卡驱动重置、画面缺失、传输层断线或跨机体验。

### 共享 SDK 的独立提案

先在未经改动的剑王运行时上验证玩家版。只有在单独的上游工作树里才考虑 [WID2 补丁](maintenance/wid2-guest.patch)。这份差异只触及 SDK 和它的回归测试，未写进上游、七批补丁或玩家包。可先用 `git apply --check` 对照目标版本，再在临时独立工作树验证。用 `maintenance/verify_lobby.py <玩家树> <独立修订的SDK> --sdk-only` 跑不加载雷番插件的对照。正常静态及联机测试一律使用未修改的 SDK，不能将实验 NRO 覆盖玩家安装。

## 新版 SDK 与旧装备

十四个 GU 原生类别由剑王 WID2 处理。保留两个姓名字段、等级及武器专用数据。玩家版在旧 WID1 环境下单独处理兼容显示。请分别验证两套环境，不根据单机显示推断混合版本可用。审查版保留剑王的 WID2 实现，旧协议兼容文件和单独地图的打包选项仅在玩家增量中出现。

[只读装备核对](maintenance/equipment/save_guard.py)支持 V1、V2、V3。V3 支持弩配件、猎虫及由武器控制器解释的 WCM2 参数，例如战灰。检查配件组合、猎虫字节边界和清单类别。扩展武器的 custom 字段只核对 1 至 8 个字节的边界及非空内容，不解析、补零或改写。更换 SDK 或控制器前备份整套角色文件，测试时在副本中核对武器实例、强化等级、装饰品和配装引用。不要把 V3 附档交给旧版装备助手 1.1.0 或旧 SDK。助手仍使用原始验证清单，遇到 V3 停止自动安装。运行下面的合成样例不会打开正式游戏。

~~~powershell
py -3.12 -B -m unittest discover -s maintenance/equipment -p test_save_guard.py
~~~

## 同一场四人任务的复核

[多人复核脚本](maintenance/party_logs.py)仅在维护者电脑上离线读取文本或 gzip 日志。队友不用安装它。请按猎人槽位 0 到 3 提供同一局日志，保留原件在本地，勿提交带昵称、地址或存档路径的日志。各端系统时间可以不同。可先用下列命令生成仅含游戏字段的摘要。

```powershell
py -3.12 -B maintenance/party_logs.py 0.log 1.log 2.log 3.log
py -3.12 -B -m unittest discover -s maintenance -p test_party_logs.py
```

默认选最后一次雷番启动，添加 `--hunt 1` 可选首场。脚本通过本地命中或控怪记录核对端号，并比较版本、档位、模式、部位耐久、硬直次数和伤害报告。需由维护者先核实是同一局。同配置的不同房间没有通用的唯一任务标识。

队员可以先后退出，工具单独核对留场的猎人。`members` 按各自日志顺序记录战斗中的队员掩码。只有记录能兼容、仍在场的席位认同相同名单，才比较留场成员。断线后各端只看到自己、重连期间名单反增或缺少共识时，`ending_roster` 为 `null`，不能标为换主成功。最后一次非零体力采样后的名单变化存入 `after_last_sample`。

若有人离开且留场名单一致，另看 `survivors` 中的席位、零血、特效清空和回到酒馆的名单。它只统计留场成员，保留原有四人缺项警告。不同电脑只比较各端本地的离场时长。记录追加到同一文件时，下次启动进入酒馆不会计入上一局。

两只番人的汇总都单列 `after_zero` 和 `after_zero_amount`。前者统计接收方记录血量归零后才出现的分发条数，后者为这些报告标注的伤害总额。按照该端日志先后次序判断，不跨设备相减时间戳。它们仍参与上报和接收的配对，但不能再计作有效扣血。致死一击可能超过剩余血量，持续伤害也会扣血，不能用“全体上报减去迟到金额”倒推出最终实扣。

添加 `--ledger` 可逐次核对由控怪端记录的扣血。`contacts` 每项依次为来源槽、报告号、命中部位、伤害。控怪端的直接扣血没有报告号，补偿记录也无来源槽。远端同槽直击和追伤可合成一份报告，按本地日志顺序逐笔加至上报金额。`resets` 保存硬直槽与此次超出剩余耐久的数值。`previous_receipts` 保留旧控制者已写入但接管者尚未收到的旧回执，`after_kill` 保留控怪端血量归零后的迟到回执，二者都不再作为额外扣血。日志缺行、前后无法唯一核对或交接横跨硬直重置时，输出复查原因，保留原摘要。需启用对应的命中、队伍与控怪记录。

版本 11.6 新增按七个部位汇总的 `by_part`。检查 `unmatched_damage` 和 `queued` 时再看 `recovery`。其中 `before` 表示入队前的体力，`queued` 给出七槽金额，`next_owned_hp` 只读取下一条属于本机且控制权未变的快照。`exact_delta` 只表示这两次读数之差恰好等于队列总量。期间可能又有直击，仍要对照部位、硬直重置与退出时序。即使两个金额相同，含有补偿的场次也会标为复查。

使用 `--ledger` 且七槽账目可重放时，`joint_debits` 只列同一次控怪端扣减中两名或更多猎人击中同一硬直槽的记录。按从零开始的 `update` 定位 `ledger`。查看来源、金额、部位和是否越过阈值。旧控怪者回滚和零血后的命中另列。同一次扣减不能证明队友在同一画面帧出手，武器种类须另行确认。

判断换主前先看 `room`。`host_end_by_slot` 只列战斗结束前观察到的 LDN 连接终止及原因码。`isolated_slots` 列出最后只看到自己的席位。`split` 为真表示至少两席各自孤立，不能用任何一端的血量代表全队。单个失联端也不能靠其他端的旧快照成为唯一可信的接手人。其他队员名单一致时仍可单独核对其接管。零血后正常退房不改变战斗判定。

看到 `reason 6` 只能确定该端报告信号丢失，无法仅凭它判断是建房者主动退出还是网络中断。先核对各端座位和是否同时失联，再核对攻击账目。工具保留原因码和席位，省略地址和玩家名。

退出值为 0 表示可见记录一致且四人都已回到飞行酒馆。1 表示存在需复核的差异或证据不足，2 表示输入不可用。离队、使用了其他来源的伤害、关停补偿、最后一击溢出、缺少日志等情形需要结合原记录。换主时原报告可能转入补偿队列，不能把差集直接算成漏伤或把排队当成已补。工具不会根据电脑时钟推算跨机延迟，也不能代替回城后的画面检查。

`release_ms` 只用同一份日志里 HP 首次归零到插件退场的时间差，可跨午夜。四端分别计算后最大差超过三秒时提示复核。缺少时间戳时该项可能为 `null`。角色从任务退出时各客户端清除队友模型的顺序可能不同。`post_kill_rosters` 保留此类名单变动，战斗交接只看击杀前的变化。仅凭退场时间无法判断楼梯触发或 GPU 是否释放了所有资源。

以下各版内容用于追溯历史，当前的武器数量、编译流程和验收以本节和[版本记录](VALIDATION.md)为准。

### 可选的逐笔记录

日常联机请照常打开 MHGURecomp。**只有复查命中同步时**才建议四人都开启详细记录。只开一端会缺少其他人的报告。未开启时日志仍可用于排查其他问题。发送或接收行缺失，单凭这一点无法确认漏伤。

在已验证的 MHGURecomp 0.24.1 中，逐笔报告受 `MHGU_LOG_HITSYNC` 控制。退出游戏，确认已保存上一场日志。四人分别在各自 `mhgurecomp.exe` 所在目录打开 PowerShell，核实所在目录后，运行以下可选片段启动一次测试。它只影响这次启动的进程，不写系统环境、不改存档或模组配置。游戏本身仍会照常读写进度和日志。若使用自定义用户目录或必需启动参数，应继续使用原有入口并传递同一变量，避免换档。单局结束后记得保存日志。

```powershell
$prior = $env:MHGU_LOG_HITSYNC
try {
    $env:MHGU_LOG_HITSYNC = "1"
    $game = Get-Item -LiteralPath ".\mhgurecomp.exe" -ErrorAction Stop
    Start-Process -FilePath $game.FullName -WorkingDirectory $game.DirectoryName
} finally {
    $env:MHGU_LOG_HITSYNC = $prior
}
```

非控怪猎人的报告可能合并多次命中。先按席位对比本地直接伤害和发送伤害总量，再按发送席、编号和伤害值对照控怪端记录。全员仍在且控怪席稳定时，双方同时少一笔也可能表现为收发笔数一致。若战斗中换主，按各段控制权、最后一次确认、补偿和后续体力快照另行核实。

## 历史资料

下列 11.2 至 11.3 的包体、命令、路径数和旧版兼容条件仅供版本追溯。当前规则以本页开头的维护版说明、[版本清单](release.json)和[实测范围](VALIDATION.md)为准。

## 11.3.0 的武器和补给

先看[天廊工房](plugins/em114-duremudira/docs/weapons.md)的环境和验收步骤。用 `NO55_PYTHON` 指向安装了 NumPy 的 Python，用 `NO55_XR_ARCHIVE` 指向本地 XR 爆速斧归档。使用上游完整打包时，同时启用 `--include-duremudira --include-frontier-maps --include-supremacy-doragyurosu --include-magnet-spike --include-tonfa --include-accel-axe`，让共用的飞龙种素材和三个扩展武器类别都能登记。

独立发布沿用原有地图和怪物目录。17 张武器清单使用各类目录下的 `no55.json`，20 个归档使用 `arc/frontier/no55/`。保留现有的配套组件，独立 ZIP 不打入剑王 SDK、Adam 或 XR 控制器。基础素材、原始模型与本地生成的动作表均留在构建端，勿提交到源码库。

每次更新均需复查未装雷番的队友视角、任一格已占用的临时主人名、三级制作后读档和加强补给回收。GU 普通任务可验证入门款和试作款，扩展武器仍需队友安装相应类别。天廊任务需所有人使用同版地图、怪物与任务。若切换环境后构建目录发生变化，Rust 二进制可包含不同的路径信息，应再核对源码树、独立资源和同一目录的干净重编结果。

## 11.2.3 的构建与装备适配

发行包 SHA-256 为 `ced8fb8faee5bc12f1b41e046c8987214b2be189060bb9671f35478f01852828`。本次基于上游 `bb7437a2`。装备适配单独维护，不向剑王核心、Forge 或武器控制器加钩子。仅安装剑王整包和雷番时，跳过装备工具。

### 装备助手 1.1.0

玩家选择含 `mhgurecomp.exe` 的目录，运行一次 Windows x64 的 `No55-Setup.exe`，点击「备份并安装自检」。此后直接运行原游戏。沿用 1.0 的备份、分卷及撤销链。原版助手的启动器、桌面图标可闲置。玩家无需 Python 或服务，助手只核对本地文件，不下载模组。

- 仅验证 MHGURecomp 0.23.5 Windows x64 的指定发行文件。使用引擎模块 API 1 的启动时点和本版导出的内部符号 `g_save_dir`。后者不属于稳定接口。移植到其他版本前，须核对实际运行目录、存档和模组列表的读取顺序，再更新主程序摘要、版本条件和回归证据。
- 安装器在 `engine_modules/enabled.txt` 登记 `No55Equipment`，备份原列表。模块在 `ui_init` 后、`boot` 前校验同目录的 `EquipmentCheck.exe` 并等待它退出。引擎本身没有装备更新接口。安装时授权的独立检查程序负责处理本地装备文件，模块本身不改游戏或 Forge 内存、不调用游戏启动命令。检查进程核对父进程、实际存档路径、本机编码、加载顺序和已有授权记录。启动时如需重排模组要求退出重装，不修改玩家开关。
- 校验失败后模块取消本次启动，退出码为 30。返回 false 只能让引擎卸载模块并继续，因此不能用于保护存档。只有引擎实际加载此模块时才有检查。禁用、移走 DLL、从其他引擎目录启动、引擎拒绝载入 DLL 均可跳过保护。检查当次日志中的 `[No55 Equipment] preflight passed` 必须早于 `[mods]`，不能只看历史报告。
- 在 `No55-backups/Equipment-v1/last-start.json` 查看最近一次结果。只在本机保存，不随包发布。玩家可在原安装器单独关闭自检，已安装的适配文件保留。

- 依赖已启用的 Forge、剑王 SDK 和边境武器、Adam SDK、武器公共组件、边境武器配套、Adam 新增武器合集。按当前加载顺序检查实际覆盖。开关冲突须先由玩家处理。
- 首次按已核验的模板生成八个文件。重新覆盖原归档也会重新检查。只接受允许范围内的武器数值、同模板新编号及同布局纹理。关键二进制改版、旧装备身份或派生变化不能自动放行。更新审核需同时检查 `equipment_setup.CHECKED`、`installer_order.BINDINGS` 和 `adapt` 的结构摘要，先用新输入跑隔离回归再发版。
- 存档只读。更改模组前将有效存档备份到游戏目录下 `No55-backups/Equipment-v1/runs`。重用的原始文件按摘要放入 `objects`，不要只保存 active.json。撤销仅回退受管模组文件和加载列表，遇到装备降级、缺失、外部修改等会拒绝。中断后再次安装会先尝试恢复。没有自动回写存档的功能。
- 主模组补丁与装备助手分离。以下命令仅给维护人员。构建使用完整 CPython 3.12 x64、Tcl/Tk、独立环境、PyInstaller 6.22.3 和 64 位 MinGW GCC。设置 `CC` 为 gcc 可执行文件路径，`MHGU_ENGINE_HEADERS` 为含 engine_module_api.h 的 MHGURecomp runtime 目录。发布输出放仓库外，包含运行库许可。用 `NO55_TEST_MODS` 指向隔离副本的 mods，`NO55_TEST_ARC` 指向完整原始 Adam 磁斩锤归档，以执行含原始输入的测试。

```powershell
py -3.12 -m venv ../equipment-env
& ../equipment-env/Scripts/python.exe -m pip install pyinstaller==6.22.3
& ../equipment-env/Scripts/python.exe -B -m unittest discover -s maintenance/equipment
& ../equipment-env/Scripts/python.exe -B maintenance/equipment/build_portable.py ../equipment-dist
```

打包后用独立副本测试只读检查、首次安装、重复运行、同结构升级、危险更新、回退和恢复。程序支持 `--mode check`、`--mode install`、`--mode disable`、`--mode undo`，均须附 `--game` 和游戏目录之外的新 `--report` JSON 路径。该测试入口不创建桌面快捷方式，不启动游戏。报告仅留本地。使用含真实存档的副本时，结束后核对原始摘要并清理副本。

### 本地重建（旧版手动工具）

仅适用于同时使用 202612231731、Adam 3.3.0 武器配套和已核对的新增武器合集的环境。需要 Python 3.12 标准库。输入为完整原始模组目录的副本，输出为 mods 之外的新目录。在已经分卷的机器上应从完整原包重建输入副本。不要把大归档放回游戏的生效路径来运行工具。

```powershell
py -3.12 -B maintenance/equipment/legacy_levels.py $InputMods $Output
```

也可双击同目录的 stage_equipment.pyw，选择输入和输出位置。工具核对上游、Adam 主清单及附表的六个摘要和额外磁斩锤 ARC 摘要，生成两份装备表与六个归档。4097 和 4353 使用剑王的八级试作型，其他武器保留 Adam 派生和数值。六个重型武器仅更改 archive 字段，4194 与 4203 使用同一分卷。本机四种重模型同场读取时，分卷原尺寸版本仍会退出。仅 15 份 2048 级纹理从自带的 1024 级开始装入，其余 mip 原字节保留。雷番和地图资源不经过这一步。既有配装指纹无法匹配时不要覆盖原记录。

1. 先在隔离环境中备份模组、加载顺序和存档。将 Adam-新增武器合集 下的 `romfs/nativeNX/arc/frontier/magnet_spike.arc` 移到 mods 外备份。不要动剑王或 Adam-1-边境武器配套 内的同名文件。Recomp 会合并 ARC，多放一份小归档仍会保留旧大包成员。
2. 新生成的 No55-Equipment-Compat 放在加载顺序中 Adam-新增武器合集 之后，后者放在 Adam-1-边境武器配套 之后。保留剑王 SDK 和基础武器层。运行下文预检，逐项核对 review。若表或插件更新，应重新审核并复测。
3. 回退时一并还原加载顺序、原始大包和适配目录。只移走适配目录会丢失分卷。原始大包启用时曾复现四人读图崩溃。请勿将本地产物及玩家数据加入维护库。

[本轮实测和边界](plugins/em114-duremudira/docs/validation.md)分别记录四人控怪权交接、四种重武器同时装载和最终四长枪通关。跨机、建房者断网和其他队伍组合还需验证。

## 11.2.2 的构建核对

发行 ZIP 的 SHA-256 为 `ac23d15dc5f28f463e212132e4926dc31623e68bbb9344ffcb9809bc9ae1febc`。剑王基准仍为 bb7437a2。重建雷番插件和三档任务，保留上一版天廊、怪物主体 ARC 和独立索引。所有 68 条路径与 11.2.1 相同。不能只替换 NRO 或独立 EXT，零报酬的力尽初始化要求插件与任务一致。见[任务核对](plugins/em114-duremudira/docs/quest.md)。

开发机可对下方装备预检命令增加 `--log <日志路径>`。支持本地明文及 gzip 压缩日志。输出的 observed_log 只计数识别到的事件，不包含原始行或玩家资料。提供的日志可能早于当前配置，因此独立列出，不改变当前目录的退出码。没有识别到事件也不能证明运行时兼容。

### 本机四端回归

在同一台电脑以 0.23.5 和 24 毫秒延迟参数创建本地房间。四个高防长枪测试角色从飞行酒馆柜台接下位经典任务，自动手柄输入战斗约 415 秒，未用调试击杀。全员最后的采样在楼梯 708 单位触发范围内，击杀约 24 秒后怪物退场，零报酬结算，四端回酒馆均看到猎人、武器和建筑。三位队员发出的 262 份伤害报告与控怪端按序号和伤害配对，发送至应用中位 17 毫秒，P95 为 49 毫秒，最后归零时差 238 毫秒。这只能核实该局近战命中金额与回城，未测试跨电脑、远程发射物或强制换主。测试用观察插件未进入玩家包。

## 11.2.1 的构建核对

本版以剑王 bb7437a2 为基准。发行 ZIP 摘要为 `cb2d6fac519907cb9c51212b56c52ba09f8e81279747f3d28aa008e45a15fd6d`。实测后只在 No55.md 增补上游许可说明，反查其他 67 份运行文件完全一致。实机与离线范围见[核验记录](plugins/em114-duremudira/docs/validation.md)。重建时指定 DUREMUDIRA_BLENDER、原版 PC 数据和本机派生表。将原生 ELF 放入 research/mhgu 和 research/mhfz，勿提交。网格细化和贴图处理在运行 Blender 的构建机执行，仅进入打包产物，不在游戏内重复计算。

### 装备兼容预检

开发机使用 Python 3.12 或更高版本。该工具独立于怪物插件，仅读取本机模组并解析设备上实际的覆盖关系。不要把输出附进公开提交。

```powershell
py -3.12 -B maintenance/equipment/test_preflight.py
py -3.12 -B maintenance/equipment/preflight.py $Mods --reference $FrontierPackage --require-no55
```

$Mods 指向待检查的 mods 目录，$FrontierPackage 直接包含剑王七个内容目录。返回值 0 表示未找到已知冲突，1 表示还需复核，2 表示发现阻断项，3 表示检查本身未完成。已核实的运行时摘要和扩展字段保存在 [contracts.json](maintenance/equipment/contracts.json)。可用 --contracts 指定后续 Adam 版本的独立审查结果。新增记录前须用该版实际运行时、控制器、清单及测试角色复核。预检不执行模组、不读档，不能代替游戏内的强化和配装核验。装备兼容实验不进入上游内容补丁或玩家 ZIP。

## 11.2.0 的构建核对

发行 ZIP 的 SHA-256 为 `27eafc1f2d4ac806dffb515f91795644382217b2e00bc62a6225ee4c2e762fb3`，仅用于核对这次实测的独立包。68 个路径中，怪物插件和玩家说明有改动。其余文件沿用 11.1.4 独立版。使用已核验的输入重新打包可得到相同的 ZIP。版本记录中的补丁摘要用于核对源码，和玩家包分开计算。

| 插件 | 实测包 SHA-256 | 复编核对 |
| --- | --- | --- |
| em114_duremudira | `b1cc9cd23081b4d61a9635581275ee58b601db63778a661f87715669527fba0e` | 同工具链和原路径，展开本机派生表后逐字节一致 |
| quest_index | `c5b7c379862aa26b76eb991719c80aecc10f0b663dceb96cc109a00c9be1789b` | 同工具链、原路径及原依赖锁文件下逐字节一致 |
| frontier_tenrou | `8125c81743168f89eb28ae20d8c4e1402598c09b103cf8d05ef8f33b6756dbb7` | 仍使用已测地图。新编的 24,576 字节 NRO 仅有头部与 GNU 注记内两份相同的构建标识变化，其他字节均一致 |

在不同目录复编时出现过不同的文件摘要。构建路径、依赖锁文件、工具链、生成的绑定和本地表展开方式都应记录。重编后先对照输入与差异范围，再做对应的运行测试。请保留实际产物的完整摘要，别改写标识或跳过打包器校验。

## 逐层验收

1. 阅读重放目录的 `AGENTS.md`、`docs/development.md`、`docs/content-ids.md`、`docs/build.md` 和对应插件说明。先对照本次触及的 SDK 公共接口，确认无注册、注册启用和清理路径。
2. 在重放目录按 `plugins/em114-duremudira/README.md` 的单独分发流程，配置本地输入后构建怪物与地图。先测离线脚本和单元测试，再在隔离的 Recomp 副本内验证模式、联机、结算和重复回城。记录版本、延迟、队伍构成和真实观察范围。
3. 单独任务索引只有在导出的 `quest-index/` 中才含完整 Forge 模板。在该目录按照其 README 构建与测试。该模块未写入 `No55.patch`，有需要时另行审查。
4. 检查安装包相对路径。禁止把游戏数据、个人日志、测试角色和本地兼容层带进源码增量。游戏运行时使用的共享组件版本须由全队再确认。

## 主机测试

在完整重放树里构建插件后运行 `plugins/em114-duremudira/tests/host.py`。纯网络模块还可用 Rust 2024 测试模式单独检查。使用同一份模型的完整和分档 ARC，运行 `verify_atlas.py` 比较非贴图资源和保留的每一层。ARM 回放必须使用用户本机的 GU ELF，不能把这些输入上传。

## 日常维护

推荐在完整剑王工作树开发。在上游固定版本上建立独立分支，提交审查版和玩家适配层。待本轮验收完成后，返回本仓库，用 `--refresh` 收录源码。脚本读取完整工作区中白名单路径，验证正常后更新本地维护库，保留手动提交步骤。

```powershell
py -3.12 -B maintenance/source.py ../no55-player --refresh 11.6.0-maint.1
py -3.12 -B maintenance/source.py ../mhgu-mods
git status --short
git diff --stat
git diff --check
```

请把示例版本替换成实际版本。刷新前先校验待写内容和路径。若待替换文件含手工变更，工具会列明文件并在写入前退出。重复执行相同的刷新会报告 `Updated 0 local files`，保留尚未提交的内容。若手工编辑了独立索引或范围清单，先自行复核其内容。变更包含新路径时，在 `scope.json` 按上游是否已有对应文件，分别登记 `modified` 或 `added`。撤销旧路径时也要移除不再使用的本地源码。若上游已合入某段功能，先逐项核对冲突，避免重放时重新覆盖。不要把生成物加入清单。

## 跟进剑王

- 在剑王历史所在仓库确认上游远端和分支，再执行 `git fetch upstream main`。远端名以本地配置为准。
- 把原有雷番改动作为独立提交保留下来，从新的上游提交创建另一份工作树，将雷番提交逐个用 `git cherry-pick` 移植。解决冲突并复查新 SDK、内容编号、来源和资源生命周期。不要直接把两个无共同祖先的仓库合并。
- 将通过审查的玩家改动提交到本地分支，再刷新维护库。上游固定提交必须是该分支的祖先。更新 `scope.json`，逐项核对新增、修改、复用模板以及玩家独有路径。用 `git diff --full-index --no-renames <review> <player> -- <player_modified 中的路径>` 更新 `maintenance/player.patch`，以 UTF-8 无 BOM 和 LF 保存。它只记录 `player_modified` 所列共用文件的差异，玩家独有文件由 `player_added` 列表控制。请根据清单复核数量，避免按旧版文件数截断。
- 运行 `py -3.12 -B maintenance/source.py ../no55-next --refresh 11.6.0-maint.1 --base <完整上游提交号>`。复核变更清单，再导出并将两棵树与实际编译的审查和玩家分支比对。暂不提交上游，先完成验收与授权核对。
- PR 预演在剑王历史的工作树内进行，运行 `git diff --cached` 查看全部改动。把公共接口、转换工具和怪物内容分开说明。整理测试证据时去掉设备名、角色名、绝对路径和存档。未决定提交前，停在本地审查步骤，无需点击网页上的创建请求按钮。
