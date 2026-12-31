import React, { useEffect } from 'react'
import { Spin } from 'antd'
import axios from 'axios'

const AuthCallbackPage: React.FC = () => {
  const started = React.useRef(false)
  useEffect(() => {
    if (started.current) return
    started.current = true
    axios.get('/admin/v1/auth/session', { headers: { 'X-TokReef-Session': 'browser' } })
      .then(() => window.location.replace('/'))
      .catch(() => window.location.replace('/login'))
  }, [])

  return (
    <div style={{
      display: 'flex',
      minHeight: '100vh',
      alignItems: 'center',
      justifyContent: 'center',
      background: '#f5f5f5',
    }}>
      <Spin size="large" />
    </div>
  )
}

export default AuthCallbackPage
