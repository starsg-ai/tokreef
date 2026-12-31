import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import path from 'path'

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, 'src'),
    },
  },
  server: {
    port: 3000,
    proxy: {
      '/legal': { target: 'http://127.0.0.1:8081', changeOrigin: false },
      '/session': { target: 'http://127.0.0.1:8081', changeOrigin: false },
      '/admin': {
        target: 'http://127.0.0.1:8081',
        changeOrigin: false,
      },
      '/user': {
        target: 'http://127.0.0.1:8081',
        changeOrigin: false,
      },
      '/sso': {
        target: 'http://127.0.0.1:8081',
        changeOrigin: false,
      },
      '/branding': {
        target: 'http://127.0.0.1:8081',
        changeOrigin: false,
      },
      '/public': {
        target: 'http://127.0.0.1:8081',
        changeOrigin: false,
      },
    },
  },
  build: {
    outDir: 'dist',
    rollupOptions: {
      output: {
        manualChunks: {
          'antd': ['antd', '@ant-design/icons'],
          'react-vendor': ['react', 'react-dom', 'react-router-dom'],
        },
      },
    },
  },
})
