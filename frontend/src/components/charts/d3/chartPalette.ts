// Keep requests (blue) and errors (red) first. Alternate cool and warm
// neighbours so they remain distinct under red-green colour deficiencies.
export function chartPalette(dark: boolean): string[] {
  return dark
    ? ['#60a5fa', '#ff7964', '#c498f6', '#47cd88', '#22c5e7', '#fbb553']
    : ['#2563eb', '#dc2626', '#9333c9', '#05804b', '#037baf', '#b75a03']
}
