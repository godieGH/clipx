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

/**
 * Reads a Wi-Fi join QR code (`WIFI:T:WPA;S:<name>;P:<password>;;`), undoing
 * the backslash escapes. Returns `null` if the text is not a Wi-Fi code or has
 * no network name.
 */
export function parseWifiQr(
  text: string,
): { ssid: string; passphrase: string } | null {
  if (!text.toUpperCase().startsWith("WIFI:")) return null;

  const fields: Record<string, string> = {};
  let key = "";
  let value = "";
  let inKey = true;
  let escaped = false;

  const commit = () => {
    if (key) fields[key.toUpperCase()] = value;
    key = "";
    value = "";
    inKey = true;
  };

  for (const ch of text.slice(5)) {
    if (escaped) {
      if (inKey) key += ch;
      else value += ch;
      escaped = false;
    } else if (ch === "\\") {
      escaped = true;
    } else if (ch === ";") {
      commit();
    } else if (ch === ":" && inKey) {
      inKey = false;
    } else if (inKey) {
      key += ch;
    } else {
      value += ch;
    }
  }
  commit();

  const ssid = fields["S"];
  if (!ssid) return null;
  return { ssid, passphrase: fields["P"] ?? "" };
}
