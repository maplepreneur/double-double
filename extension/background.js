/**
 * Double Double Focus — browser extension
 * Talks to the native messaging host for Focus state and redirects blocked sites.
 */

const HOST_NAME = "org.voxelnorth.double_double";
const CACHE_MS = 2000;

/** @type {{ focusActive: boolean, websites: string[], fetchedAt: number }} */
let state = {
  focusActive: false,
  websites: [],
  fetchedAt: 0,
};

function hostMatches(hostname, blocked) {
  const host = (hostname || "").replace(/\.$/, "").toLowerCase();
  if (!host) return false;
  for (const raw of blocked || []) {
    const b = String(raw).replace(/\.$/, "").toLowerCase().trim();
    if (!b) continue;
    if (host === b || host.endsWith("." + b)) return true;
  }
  return false;
}

function isExtensionPage(url) {
  return (
    !url ||
    url.startsWith("chrome-extension://") ||
    url.startsWith("moz-extension://") ||
    url.startsWith("about:") ||
    url.startsWith("chrome:") ||
    url.startsWith("edge:") ||
    url.startsWith("devtools:")
  );
}

function blockPageUrl(site) {
  const base = chrome.runtime.getURL("block.html");
  if (site) {
    return `${base}?site=${encodeURIComponent(site)}`;
  }
  return base;
}

function nmSend(message) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(HOST_NAME, message, (response) => {
        if (chrome.runtime.lastError) {
          resolve(null);
          return;
        }
        resolve(response || null);
      });
    } catch (_) {
      resolve(null);
    }
  });
}

async function refreshState(force) {
  const now = Date.now();
  if (!force && now - state.fetchedAt < CACHE_MS) {
    return;
  }
  const response = await nmSend({ type: "getState" });
  state.fetchedAt = Date.now();
  if (!response || response.type === "error") {
    state.focusActive = false;
    state.websites = [];
    return;
  }
  state.focusActive = !!(response.focusActive ?? response.focus_active);
  state.websites = response.websites || [];
}

async function maybeRedirect(details) {
  if (details.frameId !== 0) return;
  const url = details.url || "";
  if (isExtensionPage(url)) return;
  if (url.includes("/block.html")) return;

  await refreshState(false);
  if (!state.focusActive || !state.websites.length) return;

  let hostname = "";
  try {
    hostname = new URL(url).hostname;
  } catch (_) {
    return;
  }

  if (!hostMatches(hostname, state.websites)) return;

  const target = blockPageUrl(hostname);
  try {
    await chrome.tabs.update(details.tabId, { url: target });
  } catch (_) {
    /* tab may have closed */
  }
}

chrome.webNavigation.onBeforeNavigate.addListener((details) => {
  maybeRedirect(details);
});

chrome.webNavigation.onCommitted.addListener((details) => {
  maybeRedirect(details);
});

// Periodic refresh while the service worker is alive; also on install/startup.
refreshState(true);
if (chrome.alarms) {
  chrome.alarms.create("dd-focus-poll", { periodInMinutes: 1 });
  chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === "dd-focus-poll") refreshState(true);
  });
}

chrome.runtime.onStartup.addListener(() => refreshState(true));
chrome.runtime.onInstalled.addListener(() => refreshState(true));
