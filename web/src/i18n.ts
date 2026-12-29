export type Lang = "zh" | "en";

const dict: Record<Lang, Record<string, string>> = {
  zh: {
    overview: "首页",
    proxies: "代理",
    profiles: "配置",
    instances: "实例",
    connections: "连接",
    rules: "规则",
    logs: "日志",
    settings: "设置",
    logout: "退出登录",
    running: "运行中",
    stopped: "已停止",
    restart: "重启内核",
    save: "保存",
    cancel: "取消",
    delete: "删除",
    edit: "编辑",
    refresh: "刷新",
    active: "使用中",
    activate: "启用",
    preview: "预览配置",
    enhancements: "覆写增强",
  },
  en: {
    overview: "Overview",
    proxies: "Proxies",
    profiles: "Profiles",
    instances: "Instances",
    connections: "Connections",
    rules: "Rules",
    logs: "Logs",
    settings: "Settings",
    logout: "Sign out",
    running: "Running",
    stopped: "Stopped",
    restart: "Restart Core",
    save: "Save",
    cancel: "Cancel",
    delete: "Delete",
    edit: "Edit",
    refresh: "Refresh",
    active: "Active",
    activate: "Activate",
    preview: "Preview YAML",
    enhancements: "Enhancements",
  },
};

export function t(lang: Lang, key: string): string {
  return dict[lang]?.[key] || dict.zh[key] || key;
}
