// The tablet's Keep awake mod (rmKeepAwake): its own status line, as the link reads it, and its switch. The answer is
// always the tablet's, read after the command, never a flag this server keeps.
import apiService from "./api.service";

const at = (device) => `/${encodeURIComponent(device)}`;

export const keepAwake = (device) => apiService.tabletLink("GET", `${at(device)}/keep-awake`);
export const setKeepAwake = (device, on) => apiService.tabletLink("PUT", `${at(device)}/keep-awake`, { on }, true);
export const installKeepAwake = (device) => apiService.tabletLink("POST", `${at(device)}/actions/install-keepawake`);
export const removeKeepAwake = (device) => apiService.tabletLink("POST", `${at(device)}/actions/remove-keepawake`);
export const repairKeepAwake = (device) => apiService.tabletLink("POST", `${at(device)}/actions/repair-keepawake`);
