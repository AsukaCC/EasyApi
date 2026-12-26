// Keep the server's time zone and full timestamp for hover and keyboard details.
export function trendTimeTicks(dates: readonly string[]) {
  const singleDay = dates[0]?.slice(0, 10) === dates.at(-1)?.slice(0, 10)
  return {
    minSpacing: singleDay ? 36 : 64,
    callback(value: string | number) {
      const label = String(value)
      const match = /^\d{4}-(\d\d)-(\d\d)(?:[ T](\d\d:\d\d)(?::\d\d)?)?$/.exec(label)
      if (!match) return label
      const [, month, day, time] = match
      if (singleDay && time) return time
      return month + '/' + day + (time ? ' ' + time : '')
    },
  }
}

export function formatDashboardCost(amount: number | null | undefined): string {
  const value = typeof amount === 'number' && Number.isFinite(amount) ? amount : 0
  if (value >= 1000) return (value / 1000).toFixed(2) + 'K'
  return value.toFixed(value >= 1 ? 2 : value >= 0.01 ? 3 : 4)
}
