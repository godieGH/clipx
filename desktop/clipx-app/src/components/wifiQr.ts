/**
 * The text of a standard Wi-Fi join QR code, which phone cameras and system
 * scanners understand: `WIFI:T:WPA;S:<name>;P:<password>;;`.
 *
 * The characters `\ ; , : "` have a meaning inside the code and are escaped
 * with a backslash.
 */
export function wifiQrPayload(ssid: string, passphrase: string): string {
  const escape = (value: string) => value.replace(/([\\;,:"])/g, "\\$1");
  const security = passphrase ? "WPA" : "nopass";
  const password = passphrase ? `P:${escape(passphrase)};` : "";
  return `WIFI:T:${security};S:${escape(ssid)};${password};`;
}
