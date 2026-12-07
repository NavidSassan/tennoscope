// Time labels for the Resets view (F14). Every reset is a UTC boundary.

const monthAbbr = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']

/** Unix seconds -> `7 Dec`, in UTC: every reset in this view is a UTC boundary. */
export function utcDay(unix: number): string {
  const d = new Date(unix * 1000)
  return `${d.getUTCDate()} ${monthAbbr[d.getUTCMonth()]}`
}

/** Seconds left -> `2d 4h`, `3h 12m` or `12m`, the way the Python overlay counts down. */
export function timeLeft(seconds: number): string {
  if (seconds <= 0) return 'resetting'
  const d = Math.floor(seconds / 86400), h = Math.floor(seconds % 86400 / 3600), m = Math.floor(seconds % 3600 / 60)
  return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`
}
