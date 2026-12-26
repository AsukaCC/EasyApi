/** Snapshot only checked rows on this page. An empty selection never means all. */
export function selectedAccountIds(ids: readonly string[], rows: readonly { id: string }[]): string[] {
  const visible = new Set(rows.map((row) => row.id))
  return [...new Set(ids)].filter((id) => visible.has(id))
}
