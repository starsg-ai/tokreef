import { useState, useRef, useCallback } from 'react'
import type { FormInstance } from 'antd'

/**
 * Tracks whether an Ant Design form has been modified from its snapshot state.
 *
 * Usage:
 *   const tracker = useFormDirty(form)
 *   // after loading/setting values:
 *   tracker.takeSnapshot()
 *   // on <Form>:
 *   <Form onValuesChange={tracker.onValuesChange} ...>
 *   // on <Button>:
 *   <Button disabled={!tracker.dirty} ...>
 */
export function useFormDirty(form: FormInstance) {
  const [dirty, setDirty] = useState(false)
  const snapshotRef = useRef<string>('')

  const takeSnapshot = useCallback(() => {
    snapshotRef.current = JSON.stringify(form.getFieldsValue())
    setDirty(false)
  }, [form])

  const onValuesChange = useCallback(() => {
    const current = JSON.stringify(form.getFieldsValue())
    setDirty(current !== snapshotRef.current)
  }, [form])

  return { dirty, onValuesChange, takeSnapshot }
}
