#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3]
}

pub struct SerialMesh3d {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>
}


impl SerialMesh3d {
    pub fn to_bin_vec(&self) -> Vec<u8> {
        let mut out: Vec<u8> = vec![];

        out.extend_from_slice(&(self.vertices.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.indices.len() as u32).to_le_bytes());

        out.extend_from_slice(bytemuck::cast_slice(&self.vertices));
        out.extend_from_slice(bytemuck::cast_slice(&self.indices));
        
        out
    }

    pub fn from_bin_slice(data: &[u8]) -> anyhow::Result<Self> {
        let mut cursor = 0;

        let num_verts = u32::from_le_bytes(data[cursor..cursor+4].try_into()?) as usize;
        cursor += 4;
        let num_indices = u32::from_le_bytes(data[cursor..cursor+4].try_into()?) as usize;
        cursor += 4;

        log::info!("{} vertices, {} indices", num_verts, num_indices);

        let vert_size = std::mem::size_of::<Vertex>();
        let vert_end = cursor + vert_size * num_verts;

        let vertices: Vec<Vertex> = bytemuck::cast_slice(&data[cursor..vert_end]).to_vec();
        cursor = vert_end;

        let index_size = std::mem::size_of::<u32>();
        let index_end = cursor + index_size * num_indices;
    
        let indices: Vec<u32> = bytemuck::cast_slice(&data[cursor..index_end]).to_vec();

        Ok(Self { vertices, indices })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_obj_file(path: &str) -> anyhow::Result<Self> {
        let (models, _materials) = tobj::load_obj(path, &tobj::GPU_LOAD_OPTIONS)?;

        let mut vertices = vec![];
        let mut index_offset: u32 = 0;

        let mut indices = vec![];

        for model in models {
            let positions = &model.mesh.positions;
            let mut normals = model.mesh.normals.clone();
            normals.resize(positions.len(), 1.0/f32::sqrt(3.0));
            let model_indices = &model.mesh.indices;

            let mut model_verts: Vec<Vertex> = positions.chunks(3).zip(normals.chunks(3))
                .map(|(pos, norm)| Vertex {
                    position: [pos[0], pos[1], pos[2]],
                    normal: [norm[0], norm[1], norm[2]]
                }).collect();

            let mut model_indices: Vec<u32> = model_indices.into_iter()
                .map(|i| i+index_offset).collect();

            index_offset += model_verts.len() as u32;

            vertices.append(&mut model_verts);
            indices.append(&mut model_indices);
        }

        Ok(Self {
            vertices, indices
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_gltf_file(path: &str) -> anyhow::Result<Self> {
        todo!()
    }
}
