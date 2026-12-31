import React from 'react'
import { Button, Result } from 'antd'

interface State {
  hasError: boolean
}

class ErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { hasError: false }

  static getDerivedStateFromError() {
    return { hasError: true }
  }

  render() {
    if (this.state.hasError) {
      return (
        <Result
          status="error"
          title="Something went wrong"
          subTitle="The page failed to load. Please try refreshing."
          extra={
            <Button type="primary" onClick={() => window.location.reload()}>
              Refresh
            </Button>
          }
        />
      )
    }
    return this.props.children
  }
}

export default ErrorBoundary
