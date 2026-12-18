import { expect, it } from 'vitest'
import { getDefaultImagePreviewPrice, getImagePricePlaceholder, imagePricingI18nKey } from '../groupsImagePricing'

it('shows OpenAI image pricing and uses the same values in previews', () => {
  expect(imagePricingI18nKey('title')).toBe('admin.groups.imagePricing.title')
  for (const [key, price] of [['image_price_1k', '0.134'], ['image_price_2k', '0.201'], ['image_price_4k', '0.268']] as const) {
    expect(getImagePricePlaceholder(key)).toBe(price)
    expect(getDefaultImagePreviewPrice(key)).toBe(Number(price))
  }
})
