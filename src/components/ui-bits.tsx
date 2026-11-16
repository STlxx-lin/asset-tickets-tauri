import type { ReactNode } from "react";
import { Spinner } from "@/components/base/spinner/spinner";

export function Card({ title, children, extra }: { title: string; children: ReactNode; extra?: ReactNode }) {
  return (
    <section className="rounded-xl border border-separator-border bg-background-primary-default">
      {/* 抽屉可缩到 400px：标题不折行、按钮组整体换到下一行，避免「当前/状态」竖排 */}
      <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 border-b border-separator-border px-4 py-2">
        <span className="whitespace-nowrap text-xs font-semibold text-text-secondary">{title}</span>
        {extra ? <div className="flex shrink-0 flex-wrap items-center gap-1">{extra}</div> : null}
      </div>
      <div className="p-4">{children}</div>
    </section>
  );
}

export function Field({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="text-caption-2-regular text-text-secondary tracking-normal leading-normal">{label}</div>
      <div className="mt-0.5 truncate text-body-2-medium text-text-primary tracking-normal leading-normal" data-selectable>
        {value || "--"}
      </div>
    </div>
  );
}

export function InlineSpinner({ label }: { label: string }) {
  return (
    <div className="flex items-center gap-2 p-4 text-xs text-text-secondary">
      <Spinner size="sm" />
      {label}
    </div>
  );
}
