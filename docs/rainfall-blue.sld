<?xml version="1.0" encoding="UTF-8"?>
<StyledLayerDescriptor version="1.0.0"
  xmlns="http://www.opengis.net/sld"
  xmlns:ogc="http://www.opengis.net/ogc"
  xmlns:xlink="http://www.w3.org/1999/xlink">
  <NamedLayer>
    <Name>rainfall</Name>
    <UserStyle>
      <Name>rainfall</Name>
      <Title>Rainfall — dark to light blue</Title>
      <FeatureTypeStyle>
        <Rule>
          <RasterSymbolizer>
            <ColorMap>
              <ColorMapEntry color="#08306b" quantity="0" label="0" />
              <ColorMapEntry color="#08519c" quantity="750" label="750" />
              <ColorMapEntry color="#2171b5" quantity="1500" label="1500" />
              <ColorMapEntry color="#6baed6" quantity="3000" label="3000" />
              <ColorMapEntry color="#deebf7" quantity="7500" label="7500" />
            </ColorMap>
          </RasterSymbolizer>
        </Rule>
      </FeatureTypeStyle>
    </UserStyle>
  </NamedLayer>
</StyledLayerDescriptor>
