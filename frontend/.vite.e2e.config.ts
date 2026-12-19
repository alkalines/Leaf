import base from "./vite.config"

export default {
  ...base,
  server: {
    port: 5174,
    strictPort: true,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:18080",
        changeOrigin: true,
        ws: true,
      },
    },
  },
}
