# R23-LTS · 天廊双番人工房

以 [剑王 main 的 6fb082cf](https://github.com/super-wzk/mhgu-mods/commit/6fb082cff2106cad0343dd506e23e3eff59c6fbc) 为独立基线，包含双番人、天廊、工房和配套转换工具。请直接应用本版补丁，不叠加 R19。游戏原始数据和外观包由构建者本地提供。沿用[发布与授权范围](../../PUBLISHING.md)。

本次更新 5 件外观，分别为白皇冰弓（16710）、白皇冰爆速斧（16718）、苍皇冰铳枪（16749）、苍皇冰弓（16750）、苍皇冰爆速斧（16758）。其余 29 件沿用 R20.1 原文件。白皇冰与苍皇冰的素材和生产路线仍分开，旧编号继续指向苍皇冰。

白皇冰爆速斧采用暖白、淡紫的层叠晶刃。双斧保留七骨，龙口对齐喷射端。弓按最高级霸龙弓配置，通常为扩散 Lv2、贯通 Lv4，装填数提升后追加连射 Lv4。弓表和任务索引需同时更新。

XR 版在隔离环境下逐件检查了 Classic 和 Newtype 的单机装备、任务动作和退出。每件至少有一种模式记录到猎人命中。Standard 保留独立索引，未作同等实机验证。未验证本版多人联机。

[剑王 Newtype 配套、只读核对与混装说明](NEWTYPE.md)

## 核对与检出

在本维护仓库根目录执行。把 `$upstream` 设为已有上游仓库的绝对路径，`$fresh` 设为尚不存在的新工作树绝对路径。需在本地先备好指定上游提交。第一步使用临时 Git 索引和对象目录重建整棵树，与 [source.json](source.json) 比较。Windows 检出和应用补丁时使用相同的换行符设置，避免索引校验失败。

~~~powershell
python -B maintenance/r23/replay.py $upstream
if ($LASTEXITCODE) { throw '源码校验失败' }
$patch = (Resolve-Path maintenance/r23/guardian.patch).Path
$record = Get-Content maintenance/r23/source.json -Raw | ConvertFrom-Json
if (Test-Path -LiteralPath $fresh) { throw '请选择未占用的路径' }
git -C $upstream -c core.autocrlf=false worktree add --detach $fresh $record.base
if ($LASTEXITCODE) { throw '新工作树创建失败' }
git -C $fresh -c core.autocrlf=false apply --index --whitespace=nowarn $patch
if ($LASTEXITCODE) { throw '补丁未应用' }
$tree = git -C $fresh -c core.autocrlf=false write-tree
if ($LASTEXITCODE -or $tree -ne $record.tree) { throw '源码树与发布记录不一致' }
Write-Output $tree
~~~

输出应为 `4edd3fde332034bc567989afcbf994a496b8fdb3`。源码树的校验不覆盖外部素材或编译工具链。检出后在 `plugins/em114-duremudira` 下查看构建说明，启用 `TENROU_BUNDLE=1` 和 `DUREMUDIRA_GEAR=1`。将 `NO55_ORIGINAL_ARCS` 指向与 `gear/originals.json` 对应的 27 件外观归档，含 5 件更新、22 件沿用。另 7 件保留 FZ 原型。不要从试制目录整批覆盖。

## 独立索引

[弓表转换脚本](bow_index.py) 以对应版 R20.1 的独立 Newtype 配方为输入，校验两端摘要，只修改 6 行蓄力。需要自行准备原有索引工程和配方。在维护仓库根目录选择与版本一致的一条命令，输出必须是新路径。

~~~powershell
python -B maintenance/r23/bow_index.py XR $xrSource $xrOutput
python -B maintenance/r23/bow_index.py Standard $standardSource $standardOutput
~~~

将转换结果作为对应版本的独立索引构建输入。校对[输入、输出及发行索引摘要](index.json)。保留曲射、瓶、材料、两次派生和旧号。Newtype Standard 包含 16 类，使用爆速斧及原有爆速斧角色应选 XR 版并保留配套控制器。

## 验证范围

- 只按最终归档摘要认领单机记录。白皇冰铳枪在三场测试中未记录到猎人有效命中，保留原版。磁斩锤与穿龙棍仍需补测，其他未入选的试制件同样没有进入发行包。
- 在 GU 1.4 的隔离 ARM 回放中，双斧各用男女猎人样本核对挂点、有效帧、判定和扣血。每种装备系统累计核对 1,972 个有效姿势和 192 组边界。原生武器表回放使用固定姿势，不能代替每种风格的完整连段。
- 两版分别核对 169 个文件，并对 R18.2 和 R20.1 的同版目录实做升级、回退与再次升级。实测使用隔离角色，未改动正式存档。没有对本次所有试制品给出实机或联网结论。
