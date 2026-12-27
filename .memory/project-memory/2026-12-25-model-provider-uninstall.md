---
title: "模型供应商缺文件与主动卸载分开显示"
memory_type: project
created_at: "2026-12-25 18"
updated_at: "2026-12-25 18"
decision_policy: verify_before_decision
status: active
tags: [model-provider, uninstall, settings]
---
用户反馈缺文件的模型供应商点击卸载仍留在已安装列表。此次修复由控制面区分主动卸载与意外缺文件，页面将已卸载项移出已安装统计并保留实例管理入口，避免误删历史配置或阻断重装。旧记录无法仅凭文件缺失推断卸载意图；未设截止日期，未授权清理实际环境数据。

仅仍有实例的已卸载供应商显示在独立管理入口；无实例时不留空入口。历史仅标记 artifact_missing 的记录可再次卸载，不根据缺文件自动推断主动卸载。
