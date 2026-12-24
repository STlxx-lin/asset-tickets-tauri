// 二级页的按需加载汇总：这些页面只有点进对应导航项才需要，
// 抽出独立 chunk 让首屏只付仪表盘的成本（这几张文件都是 named export，需适配 default）。
import { lazy } from "react";

export const LazyLogsCenter = lazy(() =>
  import("./LogsCenter").then((m) => ({ default: m.LogsCenter })),
);

export const LazySettingsCenter = lazy(() =>
  import("./SettingsCenter").then((m) => ({ default: m.SettingsCenter })),
);

export const LazyVideoScanPanel = lazy(() =>
  import("./VideoScanPanel").then((m) => ({ default: m.VideoScanPanel })),
);

export const LazyDbCheckPanel = lazy(() =>
  import("./DbCheckPanel").then((m) => ({ default: m.DbCheckPanel })),
);

export const LazyReportCenter = lazy(() =>
  import("./ReportCenter").then((m) => ({ default: m.ReportCenter })),
);

export const LazyCompletedGallery = lazy(() =>
  import("./CompletedGallery").then((m) => ({ default: m.CompletedGallery })),
);
