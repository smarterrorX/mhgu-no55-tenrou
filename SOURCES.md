# 上游、技术参考与许可边界

本库维护者为 smarterrorX。本次沿用 No.55 自有工程，区分了实际依赖、独立实现和本地构建输入。

| 项目 | 核对的版本 | 在本工程中的作用 |
| --- | --- | --- |
| 剑王及团队 [super-wzk/mhgu-mods](https://github.com/super-wzk/mhgu-mods) | [0f76432b](https://github.com/super-wzk/mhgu-mods/tree/0f76432b9c780df37a0de1ccea74eff04a1abcae) | 本版源树与接口基准。沿用独立插件、天廊地图和 SDK 扩展方式。玩家包使用已有运行时。|
| dongshu [MHGU-Frontier-Porting-Kit](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit) | [888e0f16](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/tree/888e0f16973c20093a386747de3071267e5711d3) | 作为移植流程的对照，参考分层核验、资产预算和资源生命周期的思路。贴图分档、粒子实例校验、回位派生与射手末发均在本项目实现。本轮未合入该套件代码、二进制或对方交付的怪物资源。 |
| [Adam-MHGU-Mods](https://github.com/wxy5592/Adam-MHGU-Mods) | [a98897f9](https://github.com/wxy5592/Adam-MHGU-Mods/tree/a98897f99f505876cf506a41fd75a24040dffee9) | 核对控制器、装备差量、技能接口和 FSK1 角色配置。玩家差异层按运行时能力启用相应适配。未打包 Adam 成品、个人表或档案。|


### 第二区的实现来源

第二区从同一剑王基线的通用模板构建。按本地提供的原始场景、动作、模型、任务与音效材料核对原作表现。公开树保留转换方法、明确的 GU 适配、构建输入说明和可复查测试。所需游戏输入及生成资源由开发者在本机另行提供。任务委托人、七语文案、GU 结算和入口连接属于本次适配。

已对照 dongshu 的公开 Kit 在物种声明、分阶段审核和联机证据方面的做法。该版公开树的第二区配置不足以构建完整多人插件。本工程独立实现运行模块与验证逻辑，未打包来件中的源码、资源表、插件或替代运行时。公开 Kit 及其许可只对应作者实际公开的内容。本仓库未新增统一许可。

## 剑王的许可

[剑王原始声明](https://github.com/super-wzk/mhgu-mods/blob/0f76432b9c780df37a0de1ccea74eff04a1abcae/LICENSE)覆盖其原创源码及文档。复制或分发适用 MIT 的软件或实质性部分时保留版权、许可及免责声明。[玩家说明](plugins/em114-duremudira/PLAY.md#上游源码声明)保留原文。将此声明一并带入需要它的分发物。使用上游模板不代表剑王认可本项目或已接受 PR。

## 番人 SDK

`crates/tenrou-sdk` 是本项目在剑王原生 API 之上的内容库。玩家继续使用自己的配套运行时。两份来源均须按各自文件与授权范围处理。未将冻树私有样品或其私有依赖加入公开重建树。

## 如需使用 dongshu 的实现

1. 先固定仓库、提交、文件路径和实际作者。[当前项目说明](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/blob/888e0f16973c20093a386747de3071267e5711d3/README.md)对权利人有权许可的原创代码、配置和文档采用 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/legalcode.zh-hans)。在许可覆盖范围内遵守条件即可使用，通常无需逐次申请。免费提供下载不自动证明用途符合非商业条件。
2. 对外分享受许可内容时，按要求保留作者、项目和来源链接、许可链接、版权及免责信息，标明改动并保留先前修改说明。分享受约束的改编内容须使用相同或许可认可的兼容协议。不得附加限制下游行使许可权利的条款或技术限制。可查阅 [中文摘要](https://creativecommons.org/licenses/by-nc-sa/4.0/deed.zh-hans) 和 [第三方声明](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/blob/554339953609226bfccfb117246cab80e040e248/THIRD_PARTY_NOTICES.md)。
3. 若要把这部分改编代码按 MIT 提交剑王，单靠署名不足。请取得所有相关权利人对具体文件的 MIT 双重授权，或将这部分留在独立项目。无法确认第三方权利的内容先不引入。也可逐文件核对 [历史 MIT 版本](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/tree/1db92cfcd0087c7c4df0e2451c838de897632161) 和 [历史声明](https://github.com/ds1556648768-ux/MHGU-Frontier-Porting-Kit/blob/554339953609226bfccfb117246cab80e040e248/LICENSE-MIT-PRIOR.md)。保留确实适用历史许可的版本、差异、作者和声明，后续新增部分单独核对。
4. 没有明确授权的私下交付物、其他模组、游戏素材、解包及反编译输出，不能因为某一个仓库有许可就一并发布。此处不为本库新增统一许可。对外分发前继续按[公开检查](PUBLISHING.md)核对范围。

### 向对方申请额外授权的范本

> 你好，我是 smarterrorX，正在维护 MHGU 的 No.55 雷番与天廊项目。希望使用你在 MHGU-Frontier-Porting-Kit 的「完整提交号」中「具体路径及函数」的原创实现，计划修改「改动内容」，将源码和编译结果提供给本项目，并向 super-wzk/mhgu-mods 提交 PR。请问你是否愿意就上述内容另行授予 MIT 许可，允许我们及上游按 MIT 使用、修改、合并和再分发，包括该许可允许的商业使用？我们会保留版权和许可声明，并列明来源与改动。请确认你可以授权的范围、共同作者及应排除的第三方内容。此请求不包括游戏素材或未单独授权的交付物。方便的话，请在仓库中加入针对上述版本和路径的授权文件，或以可保存的文字明确回复。谢谢！

将引号里的占位内容替换为实际范围后，通过对方认可的联系方式发送。保存授权原文、日期、对应版本和适用文件，并在依赖清单及 PR 说明中标明。未回复前不按 MIT 使用受限实现。
