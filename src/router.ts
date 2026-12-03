import { createRouter, createWebHashHistory } from "vue-router";
import EditorPage from "./pages/EditorPage.vue";
import GamesPage from "./pages/GamesPage.vue";
import ImagesPage from "./pages/ImagesPage.vue";
import ScriptsPage from "./pages/ScriptsPage.vue";

export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/", component: GamesPage },
    { path: "/game/:game", component: ScriptsPage, props: true },
    { path: "/game/:game/images", component: ImagesPage, props: true },
    { path: "/game/:game/edit/:file", component: EditorPage, props: true },
    { path: "/:rest(.*)", redirect: "/" },
  ],
  scrollBehavior: () => ({ top: 0 }),
});
