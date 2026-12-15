import ui from "@nuxt/ui/vue-plugin";
import { createApp } from "vue";
import App from "./App.vue";
import { router } from "./router.ts";
import "./style.css";

const app = createApp(App).use(ui).use(router);

/** Mounts the Vue app once the router resolves the initial URL. */
function mountApp() {
  app.mount("#app");
}

void router.isReady().then(mountApp);
