# 福利速递与社群友链（Indev 19.3）

主页新增可移动、缩放并记忆布局的「福利速递」磁贴；左侧「社群友链」展示QQ群与网站卡片。没有自动审核通过的活动。友链按用户提供的内容分为两栏：第一栏为 SAUMCL 项目、Supaio 的 GitLab、四川农业大学 SAU 群、Oopz 语音和宣传网页；第二栏为 SUES、SWMU、SWUST、TYUT 大学群，按英文缩写排序。

## 手动添加和审核

激活维护 Key 后，进入「设置 → 校服维护 → 福利候选」，点击「手动添加」。核对官方文章里的奖励、适用版本、购买和地区限制、领取链接及截止时间，再通过审核并保存。修改已审核活动后需重新审核。

日期可以是 `YYYY-MM-DD` 或带明确时区的 ISO 时间。仅公布日期时不补造精确时刻，玩家端按照设备日期判断该日是否已过，并提示以官方规则为准。知道确切时区与时刻时应填写 ISO 时间，例如 `2026-10-14T23:59:00-08:00`。需要兑换码的活动分别填写「获取资格截止」和「已有兑换码的兑换截止」；前者已过、后者未过时显示「仅限已有兑换码」。完全过期后不再展示，即使网络失败仍显示旧缓存，也会重新检查过期时间。

## 预览、发布与撤回

审核通过并保存后，在该活动下方选择「发布给玩家」。线上更新只涉及当前活动。修改已发布的活动后，需要重新审核并发布。撤回可从活动列表选择任何线上活动，点击「撤回活动」。活动到期后由玩家端自动隐藏。

「预览草稿」用于在本机检查已审核的活动和已启用的友链。友链页仍可导出公开清单，导出前请与当前线上清单核对。

首次启用时，在校服配置 GitLab 项目的 `main` 分支放置 `public/community.json`。已有公开配置时以当前发布的清单为初始文件。[仓库初始清单](../public/community.json)

部署新版发布 Worker 后，「刷新发布状态」应能读取公开活动。沿用校服发布的维护 Key、发布编号和 Worker 变量。`GITLAB_TOKEN` 只保存在 Worker 内。[发布服务部署](maintenance-mode.md#首次接入校服发布服务)

新版玩家端优先读取配置项目的清单，约每 15 分钟刷新。断网时沿用最近一次读取的公开清单。旧版启动器继续读取原 GitHub 和 GitLab 仓库的清单。[玩家读取地址](https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcommunity.json/raw?ref=main)

## 友链

维护页的「社群友链」中添加QQ群或网站卡片，选择所属栏目，填写名称、介绍及群号/网址，并启用后保存。各大学卡片名称以英文缩写开头，自动按字母排序；SAU 放在第一栏。QQ群可只显示群号与复制按钮；入群链接由维护人员提供，不自动推导。页面只接受普通 HTTP/HTTPS 链接，不自动加群或发送消息。首次建立维护草稿时从随包公开清单载入友链，避免初次保存覆盖已有内容。

## 社区新闻

「发现 → 社区新闻」固定使用 MUA 源 `https://mc.sjtu.cn/api-sjmcl/article/mua`，由启动器版本统一维护。玩家界面的数据源管理按钮、管理页和添加弹窗已移除，不提供添加、删除或启停新闻源的操作。旧配置中的 `discoverSourceEndpoints` 与 `discoverSourcesVersion` 不再读取或保存；导入旧设置也不会改变新闻源。

后端的新闻查询只接受固定 MUA 端点与原有 Minecraft 官方新闻端点；其他 URL 在发出网络请求前拒绝。MUA 的阅读、刷新和分页保持可用，未恢复已移除的 SJMC 发布者新闻。

## 调研来源（2026-10-25）

卡片图标使用随包文件：川农社群 Logo 由用户提供，SAUMCL Logo 沿用项目现有资源；作者头像取自 [Supaio 的 GitLab 头像](https://avatars.githubusercontent.com/u/145017690?v=4)，Oopz 图标取自[官网图标](https://staticcdn.oopz.cn/images/logo2.png)，宣传网页使用 [Chrome 官方图标](https://www.google.com/chrome/static/images/chrome-logo.svg)。这些图片随启动器打包，不依赖打开页面时联网加载。

- [Minecraft Dungeons II Capes Promos](https://www.minecraft.net/en-us/article/minecraft-dungeons-ii-capes-promos)：Aurora 披风的观看活动截止和代码兑换截止不同，说明为何需要「仅限已有兑换码」状态；文中付费内容不能一并标作无条件免费。
- [Camp Out Community Challenge](https://www.minecraft.net/en-us/article/camp-out-community-challenge)：包含 Java 皮肤与基岩版角色物品，需分辨适用版本及挑战、领取阶段。
- [Community Challenge: Chaos Sparks](https://www.minecraft.net/en-us/article/community-challenge-chaos-sparks)：包含免费附加包及外观奖励，福利类型不限于披风。

这些文章仅用于方案调研，没有未经人工审核加入玩家推送。
