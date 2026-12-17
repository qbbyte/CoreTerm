/**
 * 全局状态单例。
 *
 * 只放数据形状，不放行为：读写动作在 `ui.ts` / `session.ts` / `sftp.ts` /
 * `transfer.ts` / `credential.ts` 里，各自 `import { store } from "./state"`。
 * 这样依赖方向始终是「行为模块 → 状态模块」，不存在互相 import。
 */

import { reactive } from "vue";
import type {
  AuthPrompt,
  BatchResult,
  ConnStatus,
  FilePreviewState,
  FirewallRule,
  FirewallStatus,
  ForwardKind,
  ForwardRule,
  LocalEntry,
  PendingUpload,
  PortEntry,
  RemoteEntry,
  SessionMeta,
  SysStats,
  TermFont,
  TermTheme,
  TransferTask,
  UiTheme,
} from "../types";
import {
  readAutoLog,
  readAutoSuggest,
  readBroadcastTargets,
  readCloseToTray,
  readEmptyGroups,
  readForwardBookmarks,
  readGroupOrder,
  readHistory,
  readLoginClear,
  readLoginScript,
  readLogKeep,
  readNotifyTransfers,
  readOsBrand,
  readRecent,
  readSftpSort,
  readSnippets,
  readTermFont,
  readTermTheme,
  readTransferLimit,
  readTransfers,
  readUiTheme,
  readVerifyTransfers,
  type ForwardBookmark,
} from "./persist";
import type { SftpSortDir, SftpSortKey } from "../utils/sftp";

const sftpSort = readSftpSort();

export interface TabMeta {
  id: string;
  name: string;
  status: ConnStatus;
}

/** 单个标签的连接上下文，切标签时互不覆盖 */
export interface TabConn {
  sessionId: string;
  banner: string;
  latency: number | null;
}

export const store = reactive({
  /** 全部来自本地 sessions.json，无内置数据 */
  sessions: [] as SessionMeta[],
  /**
   * 本地终端会话：只活在这次运行里。
   *
   * 不进 `sessions.json` —— 它没有地址、没有密码，存下来换台机器也没意义；
   * 单独放一份是为了让标签、分屏、终端外壳仍能按「会话」取到名字与 shell。
   */
  localSessions: [] as SessionMeta[],
  /**
   * 快速连接的临时 SSH 会话：只活在这次运行里，不写 `sessions.json`。
   *
   * 用户没有明确「新建主机」就不该出现在主机库或会话包里，但终端外壳、连接、
   * SFTP 都按会话取配置，所以仍要有一份能按 id 找到的元数据。关标签即丢弃。
   */
  adhocSessions: [] as SessionMeta[],
  /**
   * 进容器的会话：只活在这次运行里，借用宿主机会话的连接。
   *
   * 它没有自己的地址与凭据 —— 复用宿主机那条 SSH 连接再开一条通道，
   * 所以关掉、重连都不影响宿主机标签。同样不写 `sessions.json`。
   */
  containerSessions: [] as SessionMeta[],
  sessionsLoaded: false,
  /** 没有任何主机的空目录路径（分组本身仍从会话现算，这里只补空目录） */
  emptyGroups: readEmptyGroups() as string[],
  /** 同级目录的手动顺序：父路径 → 子目录名数组 */
  groupOrder: readGroupOrder() as Record<string, string[]>,

  tabs: [] as TabMeta[],
  activeId: "",
  activeTab: "",

  /**
   * 终端分屏：key 是主标签 id，值是第二块终端的方向。
   *
   * 分屏的第二块用派生 pane 键 `${tabId}#split` 记录自己的连接状态，不占 `tabs`
   * 的位置（标题栏不该因为它多出一个标签）；配置仍复用主标签的会话。
   */
  splits: {} as Record<string, "row" | "col">,

  /** 每个标签各自的连接状态，切标签不会互相覆盖 */
  conns: {} as Record<string, TabConn>,

  /** 活动标签的连接镜像，供状态栏与文件面板读取 */
  conn: {
    status: "offline" as ConnStatus,
    sessionId: "",
    latency: null as number | null,
    term: "xterm-256color",
    banner: "",
  },

  /**
   * 正在记录的会话日志：会话 id → 日志文件绝对路径。
   *
   * 只用来给界面提示「这条会话在录制」，权威状态在 Rust 侧的日志表里 ——
   * 文件开在那边，前端这个映射丢了也不影响落盘。
   */
  logs: {} as Record<string, string>,

  /**
   * 服务端抛出的交互式认证提问（OTP / 2FA）。
   *
   * 挂在全局而不是某个标签上：提问是后端主动推的事件，同一时刻只可能有一轮
   * 在等回答（认证是串行的），而发起方可能是终端、分屏或批量执行。
   */
  authPrompt: null as AuthPrompt | null,

  /** SFTP：只在连接成功后可用，状态全部来自 Rust 侧真实结果 */
  sftp: {
    status: "idle" as "idle" | "loading" | "ready" | "error",
    remotePath: "",
    entries: [] as RemoteEntry[],
    selected: [] as string[],
    /** 当前目录的筛选关键字：子串匹配名称、不区分大小写；切目录时清空 */
    filter: "",
    /** 排序偏好，落盘到 localStorage；目录始终排在文件前面 */
    sortKey: sftpSort.key as SftpSortKey,
    sortDir: sftpSort.dir as SftpSortDir,
    /** 正在被拖动的远端条目（列表行 / 面包屑据此判断能否作为落点） */
    dragEntry: null as RemoteEntry | null,
    error: "",
    loading: false,
    /** 上传时检测到同名条目，等待用户决定 */
    pendingUpload: null as PendingUpload | null,
    /** 正在预览的远端文件（已加载部分的累计状态），null 表示没打开 */
    preview: null as FilePreviewState | null,
    /** 预览读取中（大文件或慢链路时先给个加载态） */
    previewLoading: false,
    /** 正在用本机编辑器编辑的远端文件；同时只跟踪一个，够用且状态不会打架 */
    editing: null as null | {
      sessionId: string;
      remotePath: string;
      localPath: string;
      /** 上次回传时本地文件的 mtime，用来判断"用户又存了一次盘" */
      mtime: number;
      state: "idle" | "saving" | "saved" | "error";
      savedAt: number;
    },
    /** 双栏模式：左侧多出一列本机目录，窄面板下不显示 */
    dual: false,
    localPath: "",
    localEntries: [] as LocalEntry[],
    /** 本机侧选中的绝对路径：中间那列的上传按钮要读它 */
    localSelected: [] as string[],
    localLoading: false,
    localError: "",
  },

  /** 真实传输队列：启动时从本地恢复上次记录（未完成的标为已中断） */
  transfers: readTransfers() as TransferTask[],

  /** 端口转发：只显示当前活动会话的规则，权威数据仍在 Rust 侧 */
  forwards: [] as ForwardRule[],
  /** 转发面板是否打开 */
  forwardOpen: false,

  /**
   * 资源监控。只在抽屉的资源页可见时轮询，`stats` 保留最后一次读数，
   * 因此面板关掉后状态栏还能显示上一次的 CPU / 内存占比。
   */
  sys: {
    stats: null as SysStats | null,
    error: "",
    /** 网络历史（字节/秒），给面板画折线用；只留最近 60 次采样 ≈ 2 分钟 */
    netRxHist: [] as number[],
    netTxHist: [] as number[],
  },

  /** 端口占用。刷新节奏比资源慢，进面板拉一次、之后 10 秒一轮。 */
  ports: {
    entries: [] as PortEntry[],
    source: "",
    limited: false,
    error: "",
    loading: false,
  },

  /**
   * 防火墙。跟着端口面板一起刷新（30 秒一轮），因为端口那一页的每一行都要
   * 靠它标「放行 / 未放行」。只读：这里永远只有读到的状态，没有待提交的改动。
   */
  fw: {
    backend: "none",
    installed: [] as string[],
    active: false,
    defaultIncoming: "",
    defaultOutgoing: "",
    defaultZone: "",
    rules: [] as FirewallRule[],
    needRoot: false,
    truncated: false,
    error: "",
    rawRules: 0,
    note: "",
  } as FirewallStatus,
  fwLoading: false,

  /**
   * 多机批量执行。命令、勾选的主机与结果都留在 store 里，
   * 切到终端看一眼再切回来不会白跑一遍。
   */
  batch: {
    command: "",
    /** 同时开几条连接；服务器多时 4 条够快，也不至于把自己 IP 打上黑名单 */
    concurrency: 4,
    /** 单台超时（秒） */
    timeout: 30,
    selected: [] as string[],
    running: false,
    results: [] as BatchResult[],
  },

  ui: {
    newSessionOpen: false,
    /** 从 ~/.ssh/config 导入会话的弹窗 */
    sshImportOpen: false,
    /** 会话包弹窗：null 关闭，否则是它的模式 */
    bundleOpen: null as null | "export" | "import",
    editing: null as SessionMeta | null,
    /** 正在把哪条快速连接临时会话保存进主机库；空串表示不是这条路径 */
    saveAdhocId: "",
    settingsOpen: false,
    /** 命令面板（Ctrl+K）是否打开 */
    paletteOpen: false,
    /**
     * 右侧工具面板是否展开。宽窗时占第四列（宽度可拖），窄窗（<=1100px）
     * 时变成从右侧滑出的浮层——两种情况共用这一个开关。
     */
    toolOpen: true,
    /** 左列（会话树 + 文件区）是否展开。窄窗同样退化成左侧浮层 */
    treeOpen: true,
    /** 工具面板当前页签：监控 / 转发 / 服务日志 / 传输 / 网络 / 日志 */
    toolTab: "sys" as
      "sys" | "checkup" | "docker" | "forward" | "svclog" | "transfer" | "ports" | "log",
    /**
     * 工作区当前显示什么：终端标签页，还是主机库。
     * 会话列表不再常驻一列，切会话改走「主机库」这个页面。
     */
    workView: "terminal" as "terminal" | "hosts" | "batch",
    /** 请求主机库聚焦搜索框；主机库消费后自己置回 false */
    hostSearchFocus: false,
    /** 请求左列窄树聚焦搜索框（Ctrl+Shift+F 在左列展开时走这条）；窄树消费后置回 false */
    treeSearchFocus: false,
    /** 最近连接过的会话 id，倒序；只存 id，删掉的会话在加载时过滤 */
    recent: readRecent(),
    /** 快速连接打开标签后要聚焦密码框的标签 id，终端挂载时消费一次 */
    quickFocus: "",
    /** 递增即请求活动终端拿回焦点（弹窗关掉之后用） */
    focusTick: 0,
    /** 终端配色：只有终端区跟着变，其余 UI 由 uiTheme 管 */
    termTheme: readTermTheme() as TermTheme,
    /** 界面主题：浅色 / 深色，只换 CSS 变量 */
    uiTheme: readUiTheme() as UiTheme,
    /** 字体与字号 */
    termFont: readTermFont() as TermFont,
    /** 连接成功后自动执行的命令（只影响当前会话） */
    loginScript: readLoginScript(),
    /** 执行完是否清屏，抹掉命令行本身的回显 */
    loginScriptClear: readLoginClear(),
    /** 命令联想：按历史补出灰色提示，→ 键接受 */
    autoSuggest: readAutoSuggest(),
    /**
     * 待自动连接的标签 id（工作区恢复时写入）。
     *
     * 放全局而不是塞进会话配置：它只对「这次启动恢复出来的标签」生效，
     * 标签自己挂载时取用一次就消费掉，重新挂载不会反复连。
     */
    autoConnect: [] as string[],
    /** 主机列表系统图标是否用品牌色（Ubuntu 橙 / Debian 红…） */
    osIconBrand: readOsBrand(),
    /** 新会话是否默认自动记录终端输出；单个会话可在新建 / 编辑时覆盖 */
    autoLogDefault: readAutoLog(),
    /** 会话日志最多保留几份；0 表示不限制（默认） */
    logKeep: readLogKeep(),
    /** 传输全局限速（字节/秒），0 表示不限速；对上传与下载同时生效 */
    transferLimit: readTransferLimit(),
    /** 传输完成后是否回读做 SHA-256 校验（显式开启，默认关） */
    verifyTransfers: readVerifyTransfers(),
    /** 关闭主窗口时最小化到托盘，应用继续在后台跑传输 */
    closeToTray: readCloseToTray(),
    /** 传输完成 / 失败时发系统通知 */
    notifyTransfers: readNotifyTransfers(),
    /** 待插入到活动终端的文本（由 SFTP 右键等触发，TerminalView 消费后清空） */
    termInsert: "",
    /** 递增即有一次新的插入请求，避免同一段文本被重复消费 */
    termInsertTick: 0,
    /** 快捷命令：点一下插到提示符后面，不自动执行 */
    snippets: readSnippets(),
    /** 快捷命令面板是否展开 */
    snippetsOpen: false,
    /** 快捷命令面板当前页签 */
    snippetTab: "saved" as "saved" | "recent",
    /** 命令历史：只记本机敲过的命令，不含远端回显与输出 */
    cmdHistory: readHistory(),
    /** 全局转发书签：跨会话，可勾选「连上就开」 */
    forwardBookmarks: readForwardBookmarks() as ForwardBookmark[],
    /**
     * 转发表单草稿：切到别的页签会把面板整块卸载，值放组件里会被重置回默认，
     * 所以这里只存"正在填的那几条"，不持久化到磁盘。
     */
    forwardDraft: {
      kind: "local" as ForwardKind,
      bindHost: "127.0.0.1",
      bindPort: 8080 as number | null,
      destHost: "127.0.0.1",
      destPort: 3306 as number | null,
    },
    /** 命令广播：输入同时发给其它已连接会话；不持久化，重启即关 */
    broadcast: false,
    /** 广播目标标签键（store.conns 的 key），持久化记住上次勾选 */
    broadcastSelected: readBroadcastTargets(),
  },
});
