// SPDX-License-Identifier: MIT
#include <vulkan/vulkan.h>
#include <array>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
constexpr uint32_t width = 128, height = 128;
constexpr VkDeviceSize pixels = width * height * 4;
constexpr VkFormat format = VK_FORMAT_R8G8B8A8_UNORM;

void check(bool ok, const char *message) {
    if (!ok)
        throw std::runtime_error(message);
}
void vkcheck(VkResult status, const char *message) {
    if (status != VK_SUCCESS)
        throw std::runtime_error(std::string(message) + " (" + std::to_string(status) + ")");
}

struct Test {
    VkInstance instance{};
    VkPhysicalDevice physical{};
    VkDevice device{};
    VkQueue queue{};
    uint32_t family{};
    VkCommandPool commandPool{};
    VkCommandBuffer command{};
    VkImage image{};
    VkDeviceMemory imageMemory{};
    VkImageView view{};
    VkBuffer data{};
    VkDeviceMemory dataMemory{};
    VkDescriptorSetLayout descriptors{};
    VkDescriptorPool pool{};
    VkDescriptorSet set{};
    VkPipelineLayout layout{};
    VkPipeline pipeline{};
    std::array<VkShaderModule, 2> shaders{};
    PFN_vkCmdSetFragmentShadingRateKHR setRate{};
    bool transferSource{};

    ~Test() {
        if (device) {
            vkDeviceWaitIdle(device);
            if (pipeline) vkDestroyPipeline(device, pipeline, nullptr);
            for (auto shader : shaders)
                if (shader) vkDestroyShaderModule(device, shader, nullptr);
            if (layout) vkDestroyPipelineLayout(device, layout, nullptr);
            if (pool) vkDestroyDescriptorPool(device, pool, nullptr);
            if (descriptors) vkDestroyDescriptorSetLayout(device, descriptors, nullptr);
            if (commandPool) vkDestroyCommandPool(device, commandPool, nullptr);
            if (view) vkDestroyImageView(device, view, nullptr);
            if (image) vkDestroyImage(device, image, nullptr);
            if (data) vkDestroyBuffer(device, data, nullptr);
            if (imageMemory) vkFreeMemory(device, imageMemory, nullptr);
            if (dataMemory) vkFreeMemory(device, dataMemory, nullptr);
            vkDestroyDevice(device, nullptr);
        }
        if (instance) vkDestroyInstance(instance, nullptr);
    }

    void initDevice() {
        VkApplicationInfo app{};
        app.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO;
        app.pApplicationName = "Uke VRS check";
        app.apiVersion = VK_API_VERSION_1_3;
        VkInstanceCreateInfo create{};
        create.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
        create.pApplicationInfo = &app;
        vkcheck(vkCreateInstance(&create, nullptr, &instance), "Create instance");
        uint32_t count{};
        vkcheck(vkEnumeratePhysicalDevices(instance, &count, nullptr), "Enumerate physical devices");
        std::vector<VkPhysicalDevice> found(count);
        vkcheck(vkEnumeratePhysicalDevices(instance, &count, found.data()), "Read physical devices");
        for (auto candidate : found) {
            VkPhysicalDeviceProperties properties{};
            vkGetPhysicalDeviceProperties(candidate, &properties);
            if (properties.vendorID != 0x5143 || !std::strstr(properties.deviceName, "732"))
                continue;
            physical = candidate;
            std::printf("Physical adapter %s\n", properties.deviceName);
            break;
        }
        check(physical, "Adreno 732 hardware adapter unavailable");

        auto rates = reinterpret_cast<PFN_vkGetPhysicalDeviceFragmentShadingRatesKHR>(
            vkGetInstanceProcAddr(instance, "vkGetPhysicalDeviceFragmentShadingRatesKHR"));
        check(rates, "Fragment shading rate query unavailable");
        vkcheck(rates(physical, &count, nullptr), "Count shading rates");
        std::vector<VkPhysicalDeviceFragmentShadingRateKHR> available(count);
        for (auto &rate : available)
            rate.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATE_KHR;
        vkcheck(rates(physical, &count, available.data()), "Read shading rates");
        bool coarse = false;
        for (auto rate : available)
            coarse |= rate.fragmentSize.width == 2 && rate.fragmentSize.height == 2 &&
                      (rate.sampleCounts & VK_SAMPLE_COUNT_1_BIT);
        check(coarse, "Adreno lacks 2x2 fragment shading");

        VkPhysicalDeviceFragmentShadingRateFeaturesKHR vrs{};
        vrs.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATE_FEATURES_KHR;
        VkPhysicalDeviceVulkan13Features v13{};
        v13.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
        v13.pNext = &vrs;
        VkPhysicalDeviceFeatures2 features{};
        features.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2;
        features.pNext = &v13;
        vkGetPhysicalDeviceFeatures2(physical, &features);
        check(vrs.pipelineFragmentShadingRate && v13.dynamicRendering &&
              features.features.fragmentStoresAndAtomics, "VRS benchmark features unavailable");
        vrs = {};
        vrs.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATE_FEATURES_KHR;
        vrs.pipelineFragmentShadingRate = VK_TRUE;
        v13 = {};
        v13.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
        v13.pNext = &vrs;
        v13.dynamicRendering = VK_TRUE;
        features.features = {};
        features.features.fragmentStoresAndAtomics = VK_TRUE;

        vkGetPhysicalDeviceQueueFamilyProperties(physical, &count, nullptr);
        std::vector<VkQueueFamilyProperties> families(count);
        vkGetPhysicalDeviceQueueFamilyProperties(physical, &count, families.data());
        for (; family < count && !(families[family].queueFlags & VK_QUEUE_GRAPHICS_BIT); ++family) {}
        check(family != count, "Graphics queue unavailable");
        float priority = 1.0f;
        VkDeviceQueueCreateInfo queueInfo{};
        queueInfo.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO;
        queueInfo.queueFamilyIndex = family;
        queueInfo.queueCount = 1;
        queueInfo.pQueuePriorities = &priority;
        const char *extension = VK_KHR_FRAGMENT_SHADING_RATE_EXTENSION_NAME;
        VkDeviceCreateInfo deviceInfo{};
        deviceInfo.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO;
        deviceInfo.pNext = &features;
        deviceInfo.enabledExtensionCount = 1;
        deviceInfo.ppEnabledExtensionNames = &extension;
        deviceInfo.queueCreateInfoCount = 1;
        deviceInfo.pQueueCreateInfos = &queueInfo;
        vkcheck(vkCreateDevice(physical, &deviceInfo, nullptr, &device), "Create device");
        vkGetDeviceQueue(device, family, 0, &queue);
        setRate = reinterpret_cast<PFN_vkCmdSetFragmentShadingRateKHR>(
            vkGetDeviceProcAddr(device, "vkCmdSetFragmentShadingRateKHR"));
        check(setRate, "VRS command unavailable");
    }

    VkDeviceMemory allocate(VkMemoryRequirements request, VkMemoryPropertyFlags flags) {
        VkPhysicalDeviceMemoryProperties types{};
        vkGetPhysicalDeviceMemoryProperties(physical, &types);
        for (uint32_t i = 0; i < types.memoryTypeCount; ++i) {
            if (!(request.memoryTypeBits & (1u << i)) ||
                (types.memoryTypes[i].propertyFlags & flags) != flags)
                continue;
            VkMemoryAllocateInfo allocation{};
            allocation.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
            allocation.allocationSize = request.size;
            allocation.memoryTypeIndex = i;
            VkDeviceMemory result{};
            vkcheck(vkAllocateMemory(device, &allocation, nullptr, &result), "Allocate device memory");
            return result;
        }
        throw std::runtime_error("Required memory type unavailable");
    }

    void initResources() {
        VkCommandPoolCreateInfo commands{};
        commands.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
        commands.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
        commands.queueFamilyIndex = family;
        vkcheck(vkCreateCommandPool(device, &commands, nullptr, &commandPool), "Create command pool");
        VkCommandBufferAllocateInfo commandInfo{};
        commandInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
        commandInfo.commandPool = commandPool;
        commandInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        commandInfo.commandBufferCount = 1;
        vkcheck(vkAllocateCommandBuffers(device, &commandInfo, &command), "Allocate command buffer");

        VkImageCreateInfo target{};
        target.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
        target.imageType = VK_IMAGE_TYPE_2D;
        target.format = format;
        target.extent = {width, height, 1};
        target.mipLevels = target.arrayLayers = 1;
        target.samples = VK_SAMPLE_COUNT_1_BIT;
        target.tiling = VK_IMAGE_TILING_OPTIMAL;
        target.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
        vkcheck(vkCreateImage(device, &target, nullptr, &image), "Create render image");
        VkMemoryRequirements memory{};
        vkGetImageMemoryRequirements(device, image, &memory);
        imageMemory = allocate(memory, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        vkcheck(vkBindImageMemory(device, image, imageMemory, 0), "Bind render image");

        VkImageViewCreateInfo imageView{};
        imageView.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
        imageView.image = image;
        imageView.viewType = VK_IMAGE_VIEW_TYPE_2D;
        imageView.format = format;
        imageView.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        vkcheck(vkCreateImageView(device, &imageView, nullptr, &view), "Create render view");

        VkBufferCreateInfo buffer{};
        buffer.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        buffer.size = pixels + sizeof(uint32_t);
        buffer.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
        vkcheck(vkCreateBuffer(device, &buffer, nullptr, &data), "Create counter and readback buffer");
        vkGetBufferMemoryRequirements(device, data, &memory);
        dataMemory = allocate(memory, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        vkcheck(vkBindBufferMemory(device, data, dataMemory, 0), "Bind readback buffer");

        VkDescriptorSetLayoutBinding binding{0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        VkDescriptorSetLayoutCreateInfo descriptorInfo{};
        descriptorInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        descriptorInfo.bindingCount = 1;
        descriptorInfo.pBindings = &binding;
        vkcheck(vkCreateDescriptorSetLayout(device, &descriptorInfo, nullptr, &descriptors), "Create counter layout");
        VkDescriptorPoolSize poolSize{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1};
        VkDescriptorPoolCreateInfo poolInfo{};
        poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
        poolInfo.maxSets = poolInfo.poolSizeCount = 1;
        poolInfo.pPoolSizes = &poolSize;
        vkcheck(vkCreateDescriptorPool(device, &poolInfo, nullptr, &pool), "Create descriptor pool");
        VkDescriptorSetAllocateInfo setInfo{};
        setInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        setInfo.descriptorPool = pool;
        setInfo.descriptorSetCount = 1;
        setInfo.pSetLayouts = &descriptors;
        vkcheck(vkAllocateDescriptorSets(device, &setInfo, &set), "Allocate counter descriptor");
        VkDescriptorBufferInfo storage{data, 0, sizeof(uint32_t)};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        write.pBufferInfo = &storage;
        vkUpdateDescriptorSets(device, 1, &write, 0, nullptr);
    }

    VkShaderModule load(const char *name) {
        std::ifstream file(name, std::ios::binary | std::ios::ate);
        auto length = file.tellg();
        check(length >= 20 && length <= 16384 && (length % 4) == 0, "Invalid shader file");
        std::vector<uint32_t> code(static_cast<size_t>(length) / 4);
        file.seekg(0);
        check(static_cast<bool>(file.read(reinterpret_cast<char *>(code.data()), length)), "Read shader");
        VkShaderModuleCreateInfo shader{};
        shader.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        shader.codeSize = static_cast<size_t>(length);
        shader.pCode = code.data();
        VkShaderModule result{};
        vkcheck(vkCreateShaderModule(device, &shader, nullptr, &result), "Create shader module");
        return result;
    }

    void initPipeline(const char *vertex, const char *fragment) {
        shaders[0] = load(vertex);
        shaders[1] = load(fragment);
        std::array<VkPipelineShaderStageCreateInfo, 2> stages{};
        for (unsigned i = 0; i < stages.size(); ++i) {
            stages[i].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
            stages[i].stage = i ? VK_SHADER_STAGE_FRAGMENT_BIT : VK_SHADER_STAGE_VERTEX_BIT;
            stages[i].module = shaders[i];
            stages[i].pName = "main";
        }
        VkPipelineLayoutCreateInfo pipelineLayout{};
        pipelineLayout.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
        pipelineLayout.setLayoutCount = 1;
        pipelineLayout.pSetLayouts = &descriptors;
        vkcheck(vkCreatePipelineLayout(device, &pipelineLayout, nullptr, &layout), "Create pipeline layout");

        VkPipelineVertexInputStateCreateInfo input{};
        input.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
        VkPipelineInputAssemblyStateCreateInfo assembly{};
        assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
        assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
        VkViewport viewport{0.0f, 0.0f, width, height, 0.0f, 1.0f};
        VkRect2D scissor{{0, 0}, {width, height}};
        VkPipelineViewportStateCreateInfo viewing{};
        viewing.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
        viewing.viewportCount = viewing.scissorCount = 1;
        viewing.pViewports = &viewport;
        viewing.pScissors = &scissor;
        VkPipelineRasterizationStateCreateInfo raster{};
        raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
        raster.polygonMode = VK_POLYGON_MODE_FILL;
        raster.lineWidth = 1.0f;
        VkPipelineMultisampleStateCreateInfo samples{};
        samples.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
        samples.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineColorBlendAttachmentState color{};
        color.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT |
                               VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
        VkPipelineColorBlendStateCreateInfo blend{};
        blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        blend.attachmentCount = 1;
        blend.pAttachments = &color;
        const VkDynamicState states[] = {VK_DYNAMIC_STATE_FRAGMENT_SHADING_RATE_KHR};
        VkPipelineDynamicStateCreateInfo dynamic{};
        dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
        dynamic.dynamicStateCount = 1;
        dynamic.pDynamicStates = states;
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.colorAttachmentCount = 1;
        rendering.pColorAttachmentFormats = &format;
        VkGraphicsPipelineCreateInfo graphics{};
        graphics.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
        graphics.pNext = &rendering;
        graphics.stageCount = stages.size();
        graphics.pStages = stages.data();
        graphics.pVertexInputState = &input;
        graphics.pInputAssemblyState = &assembly;
        graphics.pViewportState = &viewing;
        graphics.pRasterizationState = &raster;
        graphics.pMultisampleState = &samples;
        graphics.pColorBlendState = &blend;
        graphics.pDynamicState = &dynamic;
        graphics.layout = layout;
        vkcheck(vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &graphics, nullptr, &pipeline), "Create graphics pipeline");
    }

    void imageBarrier(VkImageLayout oldLayout, VkImageLayout newLayout,
                      VkAccessFlags previous, VkAccessFlags next,
                      VkPipelineStageFlags previousStage, VkPipelineStageFlags nextStage) {
        VkImageMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.srcAccessMask = previous;
        barrier.dstAccessMask = next;
        barrier.oldLayout = oldLayout;
        barrier.newLayout = newLayout;
        barrier.srcQueueFamilyIndex = barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.image = image;
        barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        vkCmdPipelineBarrier(command, previousStage, nextStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
    }

    uint32_t draw(uint32_t rate) {
        vkcheck(vkResetCommandBuffer(command, 0), "Reset command buffer");
        VkCommandBufferBeginInfo begin{};
        begin.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        vkcheck(vkBeginCommandBuffer(command, &begin), "Begin command buffer");
        vkCmdFillBuffer(command, data, 0, sizeof(uint32_t), 0);
        VkMemoryBarrier counter{};
        counter.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        counter.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        counter.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             0, 1, &counter, 0, nullptr, 0, nullptr);
        imageBarrier(transferSource ? VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL : VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, transferSource ? VK_ACCESS_TRANSFER_READ_BIT : 0,
                     VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                     transferSource ? VK_PIPELINE_STAGE_TRANSFER_BIT : VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                     VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT);
        VkRenderingAttachmentInfo attachment{};
        attachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        attachment.imageView = view;
        attachment.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        attachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        attachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingInfo render{};
        render.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        render.renderArea = {{0, 0}, {width, height}};
        render.layerCount = 1;
        render.colorAttachmentCount = 1;
        render.pColorAttachments = &attachment;
        vkCmdBeginRendering(command, &render);
        vkCmdBindPipeline(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
        vkCmdBindDescriptorSets(command, VK_PIPELINE_BIND_POINT_GRAPHICS, layout, 0, 1, &set, 0, nullptr);
        const VkExtent2D size{rate, rate};
        const VkFragmentShadingRateCombinerOpKHR combiner[]{
            VK_FRAGMENT_SHADING_RATE_COMBINER_OP_KEEP_KHR, VK_FRAGMENT_SHADING_RATE_COMBINER_OP_KEEP_KHR,
        };
        setRate(command, &size, combiner);
        vkCmdDraw(command, 3, 1, 0, 0);
        vkCmdEndRendering(command);
        imageBarrier(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                     VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT,
                     VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);

        VkBufferImageCopy readback{};
        readback.bufferOffset = sizeof(uint32_t);
        readback.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        readback.imageExtent = {width, height, 1};
        vkCmdCopyImageToBuffer(command, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, data, 1, &readback);
        VkMemoryBarrier host{};
        host.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        host.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT | VK_ACCESS_TRANSFER_WRITE_BIT;
        host.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT,
                             VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &host, 0, nullptr, 0, nullptr);
        vkcheck(vkEndCommandBuffer(command), "Finish command buffer");
        VkSubmitInfo submit{};
        submit.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
        submit.commandBufferCount = 1;
        submit.pCommandBuffers = &command;
        vkcheck(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE), "Submit draw");
        vkcheck(vkQueueWaitIdle(queue), "Complete draw");
        transferSource = true;

        void *mapped = nullptr;
        vkcheck(vkMapMemory(device, dataMemory, 0, VK_WHOLE_SIZE, 0, &mapped), "Map draw results");
        auto bytes = static_cast<const unsigned char *>(mapped);
        uint32_t count{};
        std::memcpy(&count, bytes, sizeof(count));
        bool passed = true;
        for (VkDeviceSize i = sizeof(count); i < pixels + sizeof(count); i += 4)
            passed &= bytes[i] == 255 && bytes[i + 1] == 0 && bytes[i + 2] == 0 && bytes[i + 3] == 255;
        vkUnmapMemory(device, dataMemory);
        std::printf("%ux%u fragments=%u pixels=%u %s\n", rate, rate, count, width * height, passed ? "PASS" : "FAIL");
        check(passed, "Pixels differ from expected RGBA color");
        return count;
    }
};
} // namespace

int main(int argc, char **argv) {
    if (argc != 3) return 64;
    try {
        Test test;
        test.initDevice();
        test.initResources();
        test.initPipeline(argv[1], argv[2]);
        auto full = test.draw(1);
        auto coarse = test.draw(2);
        check(full == width * height && coarse == full / 4,
              "VRS did not reduce fragment work to the expected rate");
        return 0;
    } catch (const std::exception &error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    }
}
