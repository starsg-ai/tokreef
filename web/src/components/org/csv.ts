// Admin CSV templates and downloads

export const ORG_CSV_TEMPLATE =
  'code,name,parent_code\n' +
  'E200,示例事业部,\n' +
  'E210,示例云平台部,E200\n' +
  'E211,示例网关组,E210\n'

export const MEMBERS_CSV_TEMPLATE =
  'employee_id,name,email,org_code\n' +
  '90001,张三,zhangsan@example.com,E211\n' +
  '90002,李四,lisi@example.com,E210\n'

export const MANAGERS_CSV_TEMPLATE =
  'employee_id,org_code\n' +
  '90001,E211\n' +
  '90002,E210\n'

export function downloadCsv(filename: string, content: string) {
  const blob = new Blob(['﻿' + content], { type: 'text/csv;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
}
