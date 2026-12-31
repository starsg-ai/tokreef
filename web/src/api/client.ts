import axios from 'axios'

const api = axios.create({
  baseURL: '/admin/v1',
  timeout: 30000,
})

const userClient = axios.create({
  baseURL: '/user/v1',
  timeout: 30000,
})

function setupInterceptors(instance: ReturnType<typeof axios.create>) {
  instance.interceptors.request.use(async (config) => {
    config.headers['X-TokReef-Session'] = 'browser'
    if (csrf) config.headers['X-TokReef-CSRF'] = csrf
    const path = (config.baseURL || '') + (config.url || '')
    const method = config.method?.toUpperCase()
    if (method && method !== 'GET' && (/^\/admin\/v1\/(system-config|system\/restart|auditors|branding|settlement-intents)(\/|$)/).test(path)) {
      const { requestProof } = await import('./proof')
      config.headers['X-TokReef-Proof'] = await requestProof(method, path, csrf)
    }
    return config
  })

  instance.interceptors.response.use(
    (response) => response,
    (error) => {
      if (error.response?.status === 401) {
        const url = error.config?.url || ''
        // Don't redirect on login or password change — let the page handle the error
        const isLoginOrPassword = url.includes('/auth/login') || url.includes('change-password')
        if (!isLoginOrPassword && csrf) {
          csrf = ''
          window.location.href = '/login'
        }
      }
      return Promise.reject(error)
    }
  )
}

setupInterceptors(api)
setupInterceptors(userClient)

export default api
export { userClient }

let csrf = ''
export function setCsrf(value: string) { csrf = value }
export const restoreSession = () => axios.get('/session/current')
export const endSession = () => axios.post('/session/logout', null, { headers: { 'X-TokReef-CSRF': csrf } })
