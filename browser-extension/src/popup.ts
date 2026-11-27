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
