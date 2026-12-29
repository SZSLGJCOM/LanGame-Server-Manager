export function isWorkshopId(value: unknown): value is string {
  return typeof value === "string" && /^[1-9]\d{5,19}$/.test(value) && BigInt(value) <= 18446744073709551615n;
}
