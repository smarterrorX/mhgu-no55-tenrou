# R19 双番人 · 近景与侵灭

以 [剑王 main 的 a4f7fb4f](https://github.com/super-wzk/mhgu-mods/commit/a4f7fb4f921b1a8fcefe65add12344c8d91fd0d3) 为基础。与 R16、R17.1 分开重放。当前维护增量包含两只番人的插件、天廊场地、工房、转换器、共享接口和测试。原版资源需自行提供。沿用[来源与发布说明](../../PUBLISHING.md)，不改变各自的许可范围。

## 核对与检出

在本维护仓库根目录执行。把 `$upstream` 设为已有上游仓库的绝对路径，`$fresh` 设为尚不存在的新工作树绝对路径。需在本地先备好指定上游提交。第一步使用临时 Git 索引和对象目录重建整棵树，与 [source.json](source.json) 比较。Windows 检出和应用补丁时使用相同的换行符设置，避免索引校验失败。

~~~powershell
python -B maintenance/r19/replay.py $upstream
if ($LASTEXITCODE) { throw '源码校验失败' }
$patch = (Resolve-Path maintenance/r19/guardian.patch).Path
$record = Get-Content maintenance/r19/source.json -Raw | ConvertFrom-Json
if (Test-Path -LiteralPath $fresh) { throw '请选择未占用的路径' }
git -C $upstream -c core.autocrlf=false worktree add --detach $fresh $record.base
if ($LASTEXITCODE) { throw '新工作树创建失败' }
git -C $fresh -c core.autocrlf=false apply --index --whitespace=nowarn $patch
if ($LASTEXITCODE) { throw '补丁未应用' }
$tree = git -C $fresh -c core.autocrlf=false write-tree
if ($LASTEXITCODE -or $tree -ne $record.tree) { throw '源码树与发布记录不一致' }
Write-Output $tree
~~~

最后输出应为 `e2a8d8266f37a9d4ac271c39decad4920b48a9cc`。使用新的空目录作为 `$fresh`，按还原后仓库内的开发指引、两个插件 README 和资源说明准备本地依赖。玩家宿主构建时设置 `TENROU_BUNDLE=1` 和 `DUREMUDIRA_GEAR=1`。仅安装这次更新时保留 R18.2 原有的同版装备索引。此增量不单独提供它的重建流程。

## 内容与验收范围

- 同一目标的侵灭冷却改为 5 秒，每层增加 0.06，最多 5 层。重新核对叠层取整、连续命中和离场复位。
- 雷番入场外环收窄近镜头厚度，冰番落地雾使用实际地面高度。变动局限于相应视觉层。造型动作、原攻击范围和伤害时序保留。冰番原有的局部翼颈自交仍待处理。
- 合入上游 Newtype 命中及防御变化。按测试夹具核查已注册路径与无注册时的行为，未分发改版通用 SDK。
- 在 GU 1.4 的隔离 ARM 回放中核查六个委托、两套 SDK 和特效提交。模拟相机不覆盖所有实机角度。本轮未做跨设备实战。来源与旁证同时丢失时仍可能少计，不能将回放结果折算成联机通过率。

R19 增量包使用 `plugins/em114-duremudira/release_r19.py`，输入为通过审核的同版 R18.2 清单、独立回放记录、两件 NRO 与两份已派生的敌人归档。维护仓库只提供源码与复验方式。已生成的内容、日志、存档及可玩包不在此仓库中。
