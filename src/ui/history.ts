export const PAGE = 64;
export class HistoryWindow {
 private limits = new Map<string, number>();
 page<T>(key: string, rows: readonly T[]) {
   const hidden = Math.max(0, rows.length - (this.limits.get(key) ?? PAGE));
   return {hidden, rows: hidden ? rows.slice(hidden) : rows};
 }
 more(key: string) {
   const n = (this.limits.get(key) ?? PAGE) + PAGE;
   this.limits.delete(key); this.limits.set(key, n);
   if (this.limits.size > 32) this.limits.delete(this.limits.keys().next().value!);
 }
}
