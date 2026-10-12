import { test as base, expect } from "@playwright/test";

/** Every page aborts requests that leave 127.0.0.1 (hard rule: no real online requests). */
export const test = base.extend<{ blockedRequests: string[] }>({
  blockedRequests: [
    async ({ context }, use) => {
      const blocked: string[] = [];
      await context.route(
        (url) => url.hostname !== "127.0.0.1",
        (route) => {
          blocked.push(route.request().url());
          return route.abort();
        },
      );
      await use(blocked);
    },
    { auto: true },
  ],
});
export { expect };
