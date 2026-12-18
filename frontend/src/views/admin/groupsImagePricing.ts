const imagePrices = {
  image_price_1k: '0.134',
  image_price_2k: '0.201',
  image_price_4k: '0.268',
}

type ImagePricingTierKey = keyof typeof imagePrices

export const imagePricingI18nKey = (key: string) => `admin.groups.imagePricing.${key}`
export const getImagePricePlaceholder = (tier: ImagePricingTierKey) => imagePrices[tier]
export const getDefaultImagePreviewPrice = (tier: ImagePricingTierKey) => Number(imagePrices[tier])
