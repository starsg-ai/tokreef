import { defaultLogo, useBrandingLogo } from '../hooks/useBrandingLogo'
import { DEFAULT_TITLE, useSiteTitle } from '../hooks/useBrandingTheme'

export default function BrandMark({ collapsed = false }: { collapsed?: boolean }) {
  const logo = useBrandingLogo()
  const title = useSiteTitle()
  const showName = !collapsed && (logo === defaultLogo || title !== DEFAULT_TITLE)
  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
      <img src={logo} alt={showName ? '' : title} style={{
        maxHeight: 32, maxWidth: collapsed || showName ? 48 : 150,
        objectFit: 'contain', borderRadius: 6,
      }} />
      {showName && (
        <span title={title} style={{
          fontSize: 20, fontWeight: 650, letterSpacing: '-0.035em', color: 'var(--tokreef-ink)',
          whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis',
        }}>{title}</span>
      )}
    </div>
  )
}
