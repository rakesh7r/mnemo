import { hostPermission, providers, type Provider } from "./providers.js";

const list = document.querySelector<HTMLElement>("#providers");
const status = document.querySelector<HTMLElement>("#status");

if (list && status && !chrome.extension.inIncognitoContext) {
  for (const provider of Object.keys(providers) as Provider[]) {
    const row = document.createElement("div");
    row.className = "provider";
    const label = document.createElement("span");
    label.textContent = providers[provider].label;
    const button = document.createElement("button");
    row.append(label, button);
    list.append(row);
    let allowed = false;

    const render = () => {
      button.textContent = allowed ? "Revoke access" : "Allow access";
      button.setAttribute("aria-label", `${button.textContent} for ${providers[provider].label}`);
      button.disabled = false;
    };

    button.textContent = "Checking access…";
    button.disabled = true;
    chrome.permissions.contains(hostPermission(provider)).then((result) => {
      allowed = result;
      render();
    }).catch(() => {
      button.textContent = "Unavailable";
    });

    button.addEventListener("click", () => {
      button.disabled = true;
      const operation = allowed
        ? chrome.permissions.remove(hostPermission(provider))
        : chrome.permissions.request(hostPermission(provider));
      operation.then(async () => {
        allowed = await chrome.permissions.contains(hostPermission(provider));
        status.textContent = allowed ? "Website access allowed." : "Website access is off.";
        render();
      }).catch(() => {
        status.textContent = "Couldn’t change website access.";
        render();
      });
    });
  }
}

const capture = document.querySelector<HTMLButtonElement>("#capture");
const stop = document.querySelector<HTMLButtonElement>("#stop");
if (capture && stop && status) {
  let activeTab: number | undefined;
  capture.disabled = stop.disabled = true;
  void chrome.tabs.query({ active: true, currentWindow: true }).then(async ([tab]) => {
    if (!tab?.id || tab.incognito || chrome.extension.inIncognitoContext) return;
    activeTab = tab.id;
    const current = await chrome.runtime.sendMessage({ operation: "state", tabId: activeTab });
    capture.disabled = current?.ok === true;
    stop.disabled = !capture.disabled;
  }).catch(() => { status.textContent = "Capture controls are unavailable."; });

  capture.addEventListener("click", () => {
    capture.disabled = true;
    void chrome.runtime.sendMessage({ operation: "begin", tabId: activeTab }).then((result) => {
      if (result?.ok) {
        status.textContent = "Capture started for this conversation.";
        stop.disabled = false;
      } else {
        status.textContent = result?.code === "site_permission_needed"
          ? "Allow access for this provider and open a saved conversation."
          : "Capture unavailable. Open Mnemo and enable browser capture for this provider.";
        capture.disabled = false;
      }
    }).catch(() => {
      status.textContent = "Capture is unavailable.";
      capture.disabled = false;
    });
  });
  stop.addEventListener("click", () => {
    stop.disabled = true;
    void chrome.runtime.sendMessage({ operation: "stop", tabId: activeTab }).then(() => {
      status.textContent = "Conversation capture stopped.";
      capture.disabled = false;
    }).catch(() => { status.textContent = "Capture controls are unavailable."; });
  });
}
